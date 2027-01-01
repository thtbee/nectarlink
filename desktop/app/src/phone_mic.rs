// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Phone as microphone (docs/protocol/mic.md), on this PC: asks a phone for
//! its microphone and plays it into an output device. Played into a virtual
//! audio cable (VB-Audio's CABLE Input, Voicemeeter), the cable's other end
//! is a microphone every app can pick; played to the speakers, it's for
//! listening in. A virtual microphone of NectarLink's own needs an audio
//! driver and is a later, separate step (GitHub #7).

use crate::i18n::tr;
use std::{
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    time::Duration,
};

use nectarlink_core::{AudioOutputDevice, DeviceId, Error, LinkState, MicSink, MirrorAudioConfig, NodeEvent};

use crate::{
    bridge::app::{describe, show_message},
    core_host,
    platform::audio_out::Player,
    second_phone,
    state::Changes,
};

#[cfg(any(windows, target_os = "linux"))]
mod auto_start;

/// Where the phone's microphone is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Off,
    /// Asked; waiting for the phone's user to tap Start.
    Asking(DeviceId),
    /// Its sound is arriving.
    Live(DeviceId),
}

static PHASE: Mutex<Phase> = Mutex::new(Phase::Off);
/// How loud the microphone plays, in percent.
static GAIN: AtomicU32 = AtomicU32::new(DEFAULT_GAIN);
/// Phones' microphones come in quieter than a headset's: a little louder
/// by default.
pub const DEFAULT_GAIN: u32 = 150;
pub const MIN_GAIN: u32 = 50;
pub const MAX_GAIN: u32 = 400;
/// The output device chosen in Settings (an endpoint ID), if any.
static OUTPUT: Mutex<Option<String>> = Mutex::new(None);
/// The sink the microphone plays through now, to move it when the output changes.
static ACTIVE: Mutex<Weak<Sink>> = Mutex::new(Weak::new());
/// The loudest sample since [`take_peak`] last asked, for the level in Settings.
static PEAK: AtomicU32 = AtomicU32::new(0);

/// How loud it was since the last call, 0 to 32768. Nothing while there's no
/// output to play on.
pub fn take_peak() -> i32 {
    PEAK.swap(0, Ordering::Relaxed) as i32
}

/// The loudest of these 16-bit samples.
#[cfg(any(windows, test))]
fn peak(pcm: &[u8]) -> u32 {
    pcm.as_chunks::<2>().0.iter().map(|p| u32::from(i16::from_le_bytes(*p).unsigned_abs())).max().unwrap_or(0)
}

/// Counts asks, so a timeout only ends the ask it was set for.
static ASKS: AtomicU64 = AtomicU64::new(0);
/// The phone chosen in Settings, or started last.
static CHOSEN: Mutex<Option<DeviceId>> = Mutex::new(None);
/// Start the phone's microphone when an app opens the one it plays into (#1665).
static AUTO_START: AtomicBool = AtomicBool::new(false);
/// How long the phone's request stays up (its notification times out then too).
const ASK_TIMEOUT: Duration = Duration::from_secs(2 * 60);

fn set_phase(phase: Phase) {
    let mut current = PHASE.lock().unwrap_or_else(|e| e.into_inner());
    if *current != phase {
        tracing::info!(?phase, "phone microphone");
        *current = phase;
        PEAK.store(0, Ordering::Relaxed);
        drop(current);
        core_host::host().hub.changed(Changes::MIC);
    }
}

pub fn phase() -> Phase {
    *PHASE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads the chosen output from the settings.
pub fn init(settings: &crate::settings::Settings) {
    *OUTPUT.lock().unwrap_or_else(|e| e.into_inner()) = settings.phone_mic_output.clone();
    *chosen() = settings.phone_mic_phone.as_deref().and_then(|phone| phone.parse().ok());
    GAIN.store(settings.phone_mic_gain.clamp(MIN_GAIN, MAX_GAIN), Ordering::Relaxed);
    AUTO_START.store(settings.phone_mic_auto_start, Ordering::Relaxed);
    #[cfg(windows)]
    auto_start::sync();
    // Set-up that waited for this restart goes on.
    #[cfg(windows)]
    crate::platform::mic_setup::finish_later();
    #[cfg(target_os = "linux")]
    let _ = std::thread::Builder::new().name("vmic-cleanup".into()).spawn(|| {
        crate::platform::vmic::cleanup_stale_sources();
        // After it: it would take the new one away.
        auto_start::sync();
    });
}

/// Stops looking for apps that use the microphone, as the app quits.
pub fn shutdown() {
    #[cfg(any(windows, target_os = "linux"))]
    auto_start::stop_watching();
}

/// Whether this PC can tell that an app opened the microphone the phone's
/// plays into. A Mac plays it on its default output only.
pub fn auto_start_supported() -> bool {
    cfg!(any(windows, target_os = "linux"))
}

/// Whether the phone's microphone starts when an app opens that one.
pub fn auto_start() -> bool {
    AUTO_START.load(Ordering::Relaxed)
}

pub fn set_auto_start(on: bool) {
    if AUTO_START.swap(on, Ordering::Relaxed) == on {
        return;
    }
    save(|s| s.phone_mic_auto_start = on);
    sync_auto_start();
    core_host::host().hub.changed(Changes::MIC);
}

/// Looks again at what apps can open, after a change to it.
fn sync_auto_start() {
    #[cfg(any(windows, target_os = "linux"))]
    auto_start::sync();
}

/// The user, not an app that opened the microphone, started or stopped it.
fn by_hand() {
    #[cfg(any(windows, target_os = "linux"))]
    auto_start::by_hand();
}

/// The phone went away while its microphone was on, or was asked for.
fn lost() {
    #[cfg(any(windows, target_os = "linux"))]
    auto_start::lost();
}

/// How loud the microphone plays, in percent.
pub fn gain() -> u32 {
    GAIN.load(Ordering::Relaxed)
}

/// Plays the microphone this loud from now on (and the next time).
pub fn set_gain(percent: u32) {
    let percent = percent.clamp(MIN_GAIN, MAX_GAIN);
    if GAIN.swap(percent, Ordering::Relaxed) == percent {
        return;
    }
    save(|s| s.phone_mic_gain = percent);
    core_host::host().hub.changed(Changes::MIC);
}

fn save(update: impl FnOnce(&mut crate::settings::Settings)) {
    if let Err(e) = crate::settings::Settings::update(&core_host::host().data_dir, update) {
        tracing::warn!(error = %e, "can't save the microphone's settings");
    }
}

/// 16-bit samples made `percent` louder, leveled off softly near full scale
/// so loud speech doesn't crackle.
pub(crate) fn amplify(pcm: &mut [u8], percent: u32) {
    if percent == 100 {
        return;
    }
    let gain = percent as f32 / 100.0;
    // Below this (a fraction of full scale) samples scale as they are.
    const KNEE: f32 = 0.7;
    for sample in pcm.as_chunks_mut::<2>().0 {
        let x = f32::from(i16::from_le_bytes(*sample)) / 32768.0 * gain;
        let magnitude = x.abs();
        let y = if magnitude <= KNEE {
            magnitude
        } else {
            KNEE + (1.0 - KNEE) * ((magnitude - KNEE) / (1.0 - KNEE)).tanh()
        };
        let out = (y.copysign(x) * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
        *sample = out.to_le_bytes();
    }
}

/// The output chosen in Settings, if any (kept when other settings save).
pub fn chosen_output() -> Option<String> {
    OUTPUT.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Names that virtual audio cables give their playback end.
const CABLES: &[&str] =
    &["cable input", "vb-audio", "voicemeeter input", "virtual cable", "virtual microphone"];

#[cfg(target_os = "linux")]
pub const VIRTUAL_MIC_ID: &str = "nectarlink:virtual_mic";
#[cfg(target_os = "linux")]
pub const VIRTUAL_MIC_NAME: &str = "NectarLink Phone Mic (Virtual Microphone, Stereo)";
#[cfg(target_os = "linux")]
pub const VIRTUAL_MIC_MONO_ID: &str = "nectarlink:virtual_mic_mono";
#[cfg(target_os = "linux")]
pub const VIRTUAL_MIC_MONO_NAME: &str = "NectarLink Phone Mic (Virtual Microphone, Mono)";

/// The output to play into: the one chosen, while it's there; else a
/// virtual audio cable, if there is one; else `None` (the default output).
pub(crate) fn preferred(devices: &[AudioOutputDevice], chosen: Option<&str>) -> Option<String> {
    if let Some(id) = chosen
        && devices.iter().any(|d| d.id == id)
    {
        return Some(id.to_owned());
    }
    devices.iter().find(|d| is_cable(&d.name)).map(|d| d.id.clone())
}

/// Whether an output with this name is a virtual audio cable.
pub fn is_cable(name: &str) -> bool {
    let name = name.to_lowercase();
    CABLES.iter().any(|cable| name.contains(cable))
}

/// The outputs and which one the microphone plays into, looked up together:
/// they can change even while the settings page is open.
pub struct Outputs {
    pub devices: Vec<AudioOutputDevice>,
    /// The one it plays into; `None` while VB-CABLE is needed and missing.
    pub output: Option<String>,
    #[cfg(windows)]
    pub cable: crate::platform::mic_setup::Cable,
    /// Only VB-CABLE will do: it was chosen, or plays now.
    #[cfg(windows)]
    pub needs_cable: bool,
}

/// The output for what's `chosen`, with `standard` VB-CABLE's playback end.
#[cfg(windows)]
fn windows_destination(
    devices: &[AudioOutputDevice],
    chosen: Option<&str>,
    standard: Option<&str>,
) -> Option<String> {
    let standard = standard.filter(|id| devices.iter().any(|device| device.id == *id));
    if chosen == Some(crate::platform::mic_setup::ROUTE) {
        // No fallback to the speakers or another virtual cable.
        return standard.map(str::to_owned);
    }
    if let Some(id) = chosen
        && devices.iter().any(|d| d.id == id)
    {
        return Some(id.to_owned());
    }
    // The 16-channel playback endpoint may come first in Windows.
    standard
        .map(str::to_owned)
        .or_else(|| preferred(devices, chosen))
        .or_else(|| devices.iter().find(|d| d.is_default).map(|d| d.id.clone()))
}

pub fn outputs() -> Outputs {
    #[allow(unused_mut)]
    let mut devices = crate::platform::audio::output_devices();
    #[cfg(target_os = "linux")]
    if crate::platform::vmic::is_available() {
        if !devices.iter().any(|d| d.id == VIRTUAL_MIC_MONO_ID) {
            devices.insert(
                0,
                AudioOutputDevice {
                    id: VIRTUAL_MIC_MONO_ID.into(),
                    name: VIRTUAL_MIC_MONO_NAME.into(),
                    is_default: false,
                },
            );
        }
        if !devices.iter().any(|d| d.id == VIRTUAL_MIC_ID) {
            devices.insert(
                0,
                AudioOutputDevice {
                    id: VIRTUAL_MIC_ID.into(),
                    name: VIRTUAL_MIC_NAME.into(),
                    is_default: false,
                },
            );
        }
    }
    #[cfg(windows)]
    {
        use crate::platform::mic_setup;
        let cable = mic_setup::look();
        if cable.is_gone() && phase() == Phase::Off {
            mic_setup::cable_was_removed();
        }
        let mut chosen = chosen_output();
        // What plays into the cable stays with it, also if nobody chose it.
        if playing_sink().is_some_and(|sink| sink.on_cable.load(Ordering::Relaxed)) {
            chosen = Some(mic_setup::ROUTE.to_owned());
        }
        let needs_cable = chosen.as_deref() == Some(mic_setup::ROUTE);
        let output =
            windows_destination(&devices, chosen.as_deref(), cable.ready().then_some(cable.render.as_str()));
        Outputs { devices, output, cable, needs_cable }
    }
    #[cfg(not(windows))]
    {
        let chosen = chosen_output();
        let output = preferred(&devices, chosen.as_deref())
            .or_else(|| devices.iter().find(|d| d.is_default).map(|d| d.id.clone()));
        Outputs { devices, output }
    }
}

/// Windows' sound devices changed, or a volume did: the cable may have come or gone.
#[cfg(windows)]
pub fn devices_changed() {
    static SEEN: AtomicU64 = AtomicU64::new(0);
    let now = crate::platform::audio::device_changes();
    if SEEN.swap(now, Ordering::Relaxed) != now {
        core_host::host().hub.changed(Changes::MIC);
    }
}

/// What the microphone plays through now.
fn playing_sink() -> Option<Arc<Sink>> {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).upgrade()
}

/// Plays the microphone into this output from now on (and the next time).
pub fn set_output(id: String) {
    #[cfg(windows)]
    if id == crate::platform::mic_setup::ROUTE {
        crate::platform::mic_setup::remember_output(chosen_output());
    }
    change_output(Some(id));
}

/// VB-CABLE was removed: back to the output from before it was chosen, unless
/// another one was picked since.
#[cfg(windows)]
pub fn leave_cable(before: Option<String>) {
    if chosen_output().as_deref() == Some(crate::platform::mic_setup::ROUTE) {
        change_output(before);
    }
}

fn change_output(id: Option<String>) {
    {
        let mut current = OUTPUT.lock().unwrap_or_else(|e| e.into_inner());
        if *current == id {
            return;
        }
        current.clone_from(&id);
    }
    save(|s| s.phone_mic_output = id);
    // Already playing: move there now rather than on the next start.
    // Closing one output and opening another takes a moment: off the window's thread.
    if let Some(sink) = playing_sink() {
        #[cfg(windows)]
        sink.on_cable.store(false, Ordering::Relaxed);
        nectarlink_core::threads::spawn("phone-mic-output", move || {
            // One at a time, each with the output chosen by then.
            static MOVING: Mutex<()> = Mutex::new(());
            let _moving = MOVING.lock().unwrap_or_else(|e| e.into_inner());
            sink.restart();
        });
    }
    sync_auto_start();
    core_host::host().hub.changed(Changes::MIC);
}

fn chosen() -> std::sync::MutexGuard<'static, Option<DeviceId>> {
    CHOSEN.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn chosen_phone() -> Option<DeviceId> {
    *chosen()
}

/// Uses `phone`'s microphone from now on (and the next time).
pub fn choose_phone(phone: DeviceId) {
    if chosen().replace(phone) == Some(phone) {
        return;
    }
    save(|s| s.phone_mic_phone = Some(phone.to_string()));
    core_host::host().hub.changed(Changes::MIC);
    // An app may be waiting for this one.
    sync_auto_start();
}

/// Goes on with the chosen phone `old`, paired again as `new`.
pub fn move_device(old: DeviceId, new: DeviceId) {
    let mut chosen = chosen();
    if *chosen == Some(old) {
        *chosen = Some(new);
    }
}

/// The phone whose microphone to use: the one asked or listened to, else
/// the chosen one while it's online, else the first online one that can lend
/// it, else the first online one (which says so if it can't).
pub fn phone() -> Option<(DeviceId, String)> {
    let current = match phase() {
        Phase::Asking(id) | Phase::Live(id) => Some(id),
        Phase::Off => None,
    };
    let chosen = chosen_phone();
    core_host::host().hub.read(|s| {
        let can = |id: &DeviceId| {
            s.matrices.get(id).and_then(|m| m.state("media.phone_mic"))
                == Some(nectarlink_core::FeatureState::Available)
        };
        s.devices
            .iter()
            .find(|d| Some(d.id) == current)
            .or_else(|| {
                s.devices.iter().find(|d| Some(d.id) == chosen && matches!(d.link, LinkState::Online { .. }))
            })
            .or_else(|| s.devices.iter().find(|d| matches!(d.link, LinkState::Online { .. }) && can(&d.id)))
            .or_else(|| s.devices.iter().find(|d| matches!(d.link, LinkState::Online { .. })))
            .map(|d| (d.id, s.name_of(&d.id).unwrap_or_else(|| d.info.name.clone())))
    })
}

/// Asks `phone` for its microphone; its user taps Start there.
pub fn start(phone: DeviceId) {
    by_hand();
    choose_phone(phone);
    ask(phone);
}

/// [`start`], for the user or for an app that opened the microphone.
fn ask(phone: DeviceId) {
    let Some(node) = core_host::node() else { return };
    let name = core_host::host().hub.read(|s| s.name_of(&phone)).unwrap_or_else(|| tr!("App", "your phone"));
    let asking = Phase::Asking(phone);
    // One phone at a time: another one's stops, and an ask there is taken back.
    if let Some(other) = replaced(phase(), asking) {
        let node = node.clone();
        core_host::spawn(async move { node.mic_stop(other).await });
    }
    set_phase(asking);
    let ask = ASKS.fetch_add(1, Ordering::Relaxed) + 1;
    // Nobody tapped Start or Not now on the phone: stop waiting when its request goes.
    core_host::spawn(async move {
        tokio::time::sleep(ASK_TIMEOUT).await;
        if ASKS.load(Ordering::Relaxed) == ask && phase() == Phase::Asking(phone) {
            end();
        }
    });
    core_host::spawn(async move {
        match node.mic_start(phone).await {
            Ok(()) => show_message(tr!("PhoneMic", "Tap Start on %1 to use its microphone.", name)),
            Err(e) => {
                // Another phone can have been asked since.
                if phase() == asking {
                    set_phase(Phase::Off);
                }
                show_message(match e {
                    Error::Unsupported => {
                        tr!("PhoneMic", "Update NectarLink on %1 to use its microphone.", name)
                    }
                    Error::Denied => tr!("PhoneMic", "The microphone is turned off for this PC on %1.", name),
                    other => describe(&other),
                });
            }
        }
    });
}

/// Stops listening (and asking).
pub fn stop() {
    by_hand();
    end();
}

/// [`stop`], for the user or because no app uses the microphone any more.
fn end() {
    let (Phase::Asking(phone) | Phase::Live(phone)) = phase() else { return };
    set_phase(Phase::Off);
    if let Some(node) = core_host::node() {
        core_host::spawn(async move { node.mic_stop(phone).await });
    }
}

/// Whether another phone than `device` is the microphone now, or was asked to
/// be. It stays that until the user picks another one here.
fn another_phone_is_on(phase: Phase, device: &DeviceId) -> bool {
    matches!(phase, Phase::Asking(d) | Phase::Live(d) if d != *device)
}

pub fn on_event(event: &NodeEvent) {
    let before = phase();
    if let NodeEvent::DeviceRemoved(device) = event {
        let mut chosen = chosen();
        if *chosen == Some(*device) {
            *chosen = None;
        }
    }
    // It started at the same moment as the other one, or before it was picked.
    if let NodeEvent::Mic { device, on: true, .. } = event
        && another_phone_is_on(before, device)
        && let Some(node) = core_host::node()
    {
        let device = *device;
        second_phone::say_in_use(second_phone::Use::Microphone, device);
        core_host::spawn(async move { node.mic_stop(device).await });
    }
    let now = after(before, event);
    if goes_with_the_connection(before, now, event) {
        lost();
    }
    set_phase(now);
}

/// Whether the microphone ends by `event` only because its phone's connection went. The end of
/// its stream and that of the connection come in either order.
fn goes_with_the_connection(before: Phase, now: Phase, event: &NodeEvent) -> bool {
    before != now && matches!(event, NodeEvent::LinkChanged { .. } | NodeEvent::Mic { lost: true, .. })
}

/// The phone whose microphone another one's took the place of: it has to stop,
/// or both would play here.
fn replaced(before: Phase, now: Phase) -> Option<DeviceId> {
    match (before, now) {
        (Phase::Asking(old) | Phase::Live(old), Phase::Asking(new) | Phase::Live(new)) if old != new => {
            Some(old)
        }
        _ => None,
    }
}

/// Where the microphone is after `event`.
fn after(phase: Phase, event: &NodeEvent) -> Phase {
    let ours = |device: &DeviceId| matches!(phase, Phase::Asking(d) | Phase::Live(d) if d == *device);
    match event {
        NodeEvent::Mic { device, on: true, .. } if !another_phone_is_on(phase, device) => {
            Phase::Live(*device)
        }
        // Stopped on the phone, or declined there before any sound came.
        NodeEvent::Mic { device, on: false, .. } if ours(device) => Phase::Off,
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } }
        | NodeEvent::DeviceRemoved(device)
            if ours(device) =>
        {
            Phase::Off
        }
        _ => phase,
    }
}

/// Where a phone's microphone goes: [`Platform::mic_sink`](nectarlink_core::Platform::mic_sink).
/// Nowhere while another phone is the microphone: the user is asked then.
pub fn sink(peer: &DeviceId) -> Option<Arc<dyn MicSink>> {
    if another_phone_is_on(phase(), peer) {
        tracing::info!(phone = %peer.short(), "another phone is the microphone; asking before it changes");
        second_phone::offer(second_phone::Use::Microphone, *peer);
        return None;
    }
    let sink = Arc::new(Sink {
        #[cfg(target_os = "linux")]
        peer: *peer,
        player: Mutex::new(None),
        config: Mutex::new(None),
        #[cfg(windows)]
        on_cable: AtomicBool::new(false),
        on_speakers: AtomicBool::new(false),
        #[cfg(target_os = "linux")]
        vmic: Mutex::new(None),
    });
    let _ = peer;
    *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = Arc::downgrade(&sink);
    Some(sink)
}

struct Sink {
    #[cfg(target_os = "linux")]
    peer: DeviceId,
    player: Mutex<Option<Player>>,
    /// The stream's format, to start again on another output.
    config: Mutex<Option<MirrorAudioConfig>>,
    /// It plays into VB-CABLE, and waits for it while it's away: what goes to
    /// an app must never come out of the speakers instead.
    #[cfg(windows)]
    on_cable: AtomicBool,
    /// It plays on the speakers, rather than into a cable or another output.
    on_speakers: AtomicBool,
    #[cfg(target_os = "linux")]
    vmic: Mutex<Option<Arc<Mutex<crate::platform::vmic::VirtualMic>>>>,
}

impl Sink {
    /// Plays into the output chosen now.
    fn restart(&self) {
        let Some(config) = self.config.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
        let selection = outputs();
        let output = selection.output;
        let on_speakers = match &output {
            None => true,
            Some(id) => crate::platform::audio::output_devices().iter().any(|d| d.is_default && d.id == *id),
        };
        self.on_speakers.store(on_speakers, Ordering::Relaxed);
        #[cfg(target_os = "linux")]
        if matches!(output.as_deref(), Some(VIRTUAL_MIC_ID | VIRTUAL_MIC_MONO_ID)) {
            self.player.lock().unwrap_or_else(|e| e.into_inner()).take();
            let out_channels = if output.as_deref() == Some(VIRTUAL_MIC_MONO_ID) { 1 } else { 2 };
            let phone_name = core_host::host().hub.read(|s| s.name_of(&self.peer));
            match crate::platform::vmic::for_stream(
                config.rate,
                config.channels,
                out_channels,
                phone_name.as_deref(),
            ) {
                Ok(vmic) => {
                    *self.vmic.lock().unwrap_or_else(|e| e.into_inner()) = Some(vmic);
                    return;
                }
                Err(e) => {
                    tracing::warn!(error = %e, "can't create virtual microphone; falling back to speaker output");
                }
            }
        }
        #[cfg(target_os = "linux")]
        self.vmic.lock().unwrap_or_else(|e| e.into_inner()).take();
        #[cfg(windows)]
        let on_cable = selection.needs_cable
            || (selection.cable.ready() && output.as_ref() == Some(&selection.cable.render));
        #[cfg(windows)]
        self.on_cable.store(on_cable, Ordering::Relaxed);
        #[cfg(windows)]
        if on_cable {
            self.on_speakers.store(false, Ordering::Relaxed);
        }
        #[cfg(windows)]
        let player = if on_cable {
            Player::start_on_cable(config.rate, u16::from(config.channels))
        } else {
            Player::start_on(output, config.rate, u16::from(config.channels))
        };
        #[cfg(not(windows))]
        let player = Player::start_on(output, config.rate, u16::from(config.channels));
        match player {
            Ok(player) => *self.player.lock().unwrap_or_else(|e| e.into_inner()) = Some(player),
            Err(e) => tracing::warn!(error = %e, "can't play the phone's microphone"),
        }
    }
}

impl MicSink for Sink {
    fn config(&self, config: MirrorAudioConfig) {
        *self.config.lock().unwrap_or_else(|e| e.into_inner()) = Some(config);
        self.restart();
    }

    fn audio(&self, _time_us: u64, mut data: Vec<u8>) {
        #[cfg(target_os = "linux")]
        if let Some(vmic) = self.vmic.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            amplify(&mut data, gain());
            vmic.lock().unwrap_or_else(|e| e.into_inner()).push_pcm(&data);
            return;
        }
        if let Some(player) = self.player.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            amplify(&mut data, gain());
            #[cfg(windows)]
            if player.is_playing() {
                PEAK.fetch_max(peak(&data), Ordering::Relaxed);
            }
            if self.on_speakers.load(Ordering::Relaxed) {
                crate::pc_mute::playing_here(&data);
            }
            player.push(data);
        }
    }

    fn ended(&self) {
        *self.config.lock().unwrap_or_else(|e| e.into_inner()) = None;
        #[cfg(target_os = "linux")]
        self.vmic.lock().unwrap_or_else(|e| e.into_inner()).take();
        self.player.lock().unwrap_or_else(|e| e.into_inner()).take();
        // Settings and Home can have looked before this.
        #[cfg(windows)]
        if self.on_cable.swap(false, Ordering::Relaxed) {
            core_host::host().hub.changed(Changes::MIC);
        }
        // The virtual microphone that was only there for this stream makes way
        // for the one that stays.
        #[cfg(target_os = "linux")]
        if auto_start() {
            crate::platform::vmic::clear_kept();
            sync_auto_start();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_meter_handles_silence_peaks_and_reset() {
        assert_eq!(peak(&[]), 0);
        assert_eq!(peak(&[0, 0, 0, 0]), 0);
        assert_eq!(peak(&[1, 0, 0, 128, 1]), 32768);
        PEAK.store(512, Ordering::Relaxed);
        assert_eq!(take_peak(), 512);
        assert_eq!(take_peak(), 0);
    }

    fn device(id: &str, name: &str, is_default: bool) -> AudioOutputDevice {
        AudioOutputDevice { id: id.into(), name: name.into(), is_default }
    }

    #[test]
    #[cfg(windows)]
    fn dedicated_microphone_uses_the_standard_pair_and_never_falls_back() {
        let route = Some(crate::platform::mic_setup::ROUTE);
        let devices = [
            device("speakers", "Speakers", true),
            device("aux", "CABLE In 16 Ch (VB-Audio Virtual Cable)", false),
            device("stereo", "CABLE Input (VB-Audio Virtual Cable)", false),
        ];
        assert_eq!(windows_destination(&devices, route, None), None);
        assert_eq!(windows_destination(&devices[..2], route, Some("stereo")), None);
        assert_eq!(windows_destination(&devices, route, Some("stereo")).as_deref(), Some("stereo"));
        assert_eq!(windows_destination(&devices, None, Some("stereo")).as_deref(), Some("stereo"));
        assert_eq!(
            windows_destination(&devices, Some("speakers"), Some("stereo")).as_deref(),
            Some("speakers")
        );
    }

    #[test]
    fn a_virtual_cable_is_preferred_until_another_output_is_chosen() {
        let devices = [
            device("spk", "Speakers (Realtek Audio)", true),
            device("cable", "CABLE Input (VB-Audio Virtual Cable)", false),
        ];
        assert_eq!(preferred(&devices, None).as_deref(), Some("cable"));
        assert_eq!(preferred(&devices, Some("spk")).as_deref(), Some("spk"));
        // The chosen one was unplugged: the cable again.
        assert_eq!(preferred(&devices, Some("usb-headset")).as_deref(), Some("cable"));
        assert_eq!(
            preferred(&[device("vm", "Voicemeeter Input (VB-Audio Voicemeeter VAIO)", false)], None)
                .as_deref(),
            Some("vm")
        );
    }

    fn samples(values: &[i16]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn read(pcm: &[u8]) -> Vec<i16> {
        pcm.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect()
    }

    #[test]
    fn louder_doubles_quiet_sound_and_levels_off_loud_sound() {
        let mut pcm = samples(&[1000, -1000, 0, 30000, -32768]);
        amplify(&mut pcm, 200);
        let out = read(&pcm);
        assert_eq!(&out[..3], &[2000, -2000, 0], "quiet sound doubles exactly");
        // Loud sound stays inside full scale, still loud, sign kept.
        assert!(out[3] > 28000 && out[3] < 32767, "{}", out[3]);
        assert!(out[4] < -28000 && out[4] > -32768, "{}", out[4]);
        // 100% leaves it as it is.
        let mut same = samples(&[123, -4567]);
        amplify(&mut same, 100);
        assert_eq!(read(&same), [123, -4567]);
    }

    #[test]
    fn the_phone_declining_or_stopping_ends_the_ask_and_the_sound() {
        let phone = DeviceId([1; 32]);
        let other = DeviceId([2; 32]);
        let mic = |device, on| NodeEvent::Mic { device, on, lost: false };
        assert_eq!(after(Phase::Off, &mic(phone, true)), Phase::Live(phone));
        // Not now on the phone: the PC stops waiting.
        assert_eq!(after(Phase::Asking(phone), &mic(phone, false)), Phase::Off);
        assert_eq!(after(Phase::Live(phone), &mic(phone, false)), Phase::Off);
        // Another phone stopping changes nothing here.
        assert_eq!(after(Phase::Asking(phone), &mic(other, false)), Phase::Asking(phone));
        assert_eq!(after(Phase::Live(phone), &NodeEvent::DeviceRemoved(phone)), Phase::Off);
        // Another phone's microphone starts by itself: the first one stays.
        assert_eq!(after(Phase::Live(phone), &mic(other, true)), Phase::Live(phone));
        assert_eq!(after(Phase::Asking(phone), &mic(other, true)), Phase::Asking(phone));
        assert_eq!(after(Phase::Asking(phone), &mic(phone, true)), Phase::Live(phone));
        // The user picks the other one: the first one has to stop.
        assert_eq!(replaced(Phase::Live(phone), Phase::Live(phone)), None);
        assert_eq!(replaced(Phase::Live(phone), Phase::Off), None);
        // Asking another phone from its Home does the same (#1658).
        assert_eq!(replaced(Phase::Live(phone), Phase::Asking(other)), Some(phone));
        assert_eq!(replaced(Phase::Asking(phone), Phase::Asking(other)), Some(phone));
        assert_eq!(replaced(Phase::Asking(phone), Phase::Asking(phone)), None);
        // The first one stopping then doesn't end the ask.
        assert_eq!(after(Phase::Asking(other), &mic(phone, false)), Phase::Asking(other));
    }

    #[test]
    fn only_a_lost_connection_lets_it_start_again_by_itself() {
        let (phone, other) = (DeviceId([1; 32]), DeviceId([2; 32]));
        let off = |lost| NodeEvent::Mic { device: phone, on: false, lost };
        let offline =
            |device| NodeEvent::LinkChanged { device, link: LinkState::Offline { last_seen: None } };
        let lost = |before, event: &NodeEvent| goes_with_the_connection(before, after(before, event), event);
        for before in [Phase::Live(phone), Phase::Asking(phone)] {
            assert!(lost(before, &offline(phone)));
            assert!(lost(before, &off(true)));
            assert!(!lost(before, &off(false)), "stopped or declined on the phone");
            assert!(!lost(before, &NodeEvent::DeviceRemoved(phone)));
            assert!(!lost(before, &offline(other)));
        }
        // The second of the two that say it.
        assert!(!lost(Phase::Off, &offline(phone)) && !lost(Phase::Off, &off(true)));
    }

    #[test]
    fn without_a_cable_it_is_the_default_output() {
        assert_eq!(preferred(&[device("spk", "Speakers", true)], None), None);
    }

    #[test]
    fn virtual_microphone_is_recognized_as_preferred_cable() {
        let devices = [
            device("nectarlink:virtual_mic", "NectarLink Phone Mic (Virtual Microphone)", false),
            device("spk", "Speakers", true),
        ];
        assert!(is_cable("NectarLink Phone Mic (Virtual Microphone)"));
        assert_eq!(preferred(&devices, None).as_deref(), Some("nectarlink:virtual_mic"));
        assert_eq!(preferred(&devices, Some("spk")).as_deref(), Some("spk"));
    }
}
