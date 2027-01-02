// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Starts the phone's microphone when an app opens the one it plays into (the
//! other end of a virtual audio cable, or the virtual microphone on Linux) and
//! stops it when the last one closes it (#1665), with the switch in Settings on.
//!
//! One thread looks whether something records there ([`MicUse`]); when to act
//! is [`CameraDemand`]'s to say, by the same rules as for the camera, only sooner. The phone
//! is asked exactly as with **Start**: it shows its request, or starts at once
//! if its user chose that for this PC.

use std::{
    sync::{
        atomic::AtomicBool,
        mpsc::{self, Receiver, Sender},
    },
    time::Instant,
};

use nectarlink_core::{ConnectionPath, FeatureState};

use super::*;
use crate::{
    camera_demand::{Act, CameraDemand, Webcam, WhyNot},
    platform::mic_use::{LOOK_EVERY, MicUse},
    state::DeviceView,
};

static DEMAND: Mutex<CameraDemand> = Mutex::new(CameraDemand::for_microphone());
/// Wakes the running thread, if there's one.
static WATCH: Mutex<Option<Sender<()>>> = Mutex::new(None);
/// The output, the switch or what plays changed since the thread looked at them.
static CHANGED: AtomicBool = AtomicBool::new(true);
/// The app quits.
static ENDED: AtomicBool = AtomicBool::new(false);

fn demand<T>(f: impl FnOnce(&mut CameraDemand) -> T) -> T {
    f(&mut DEMAND.lock().unwrap_or_else(|e| e.into_inner()))
}

fn watch() -> std::sync::MutexGuard<'static, Option<Sender<()>>> {
    WATCH.lock().unwrap_or_else(|e| e.into_inner())
}

/// The user started or stopped the microphone.
pub(super) fn by_hand() {
    demand(CameraDemand::by_hand);
}

/// The phone went away while its microphone was on, or was asked for.
pub(super) fn lost() {
    demand(CameraDemand::lost);
}

/// Watches the microphone if the switch is on. Called when the switch, the
/// output or what plays into it changes.
pub(super) fn sync() {
    if ENDED.load(Ordering::Acquire) {
        return;
    }
    CHANGED.store(true, Ordering::Release);
    let mut watch = watch();
    if let Some(wake) = watch.as_ref() {
        // The thread ends by itself with the switch off, once a microphone it
        // started has stopped.
        let _ = wake.send(());
        return;
    }
    if !auto_start() {
        return;
    }
    let (wake, woken) = mpsc::channel();
    let _ = wake.send(());
    let changed = wake.clone();
    if nectarlink_core::threads::spawn("mic-in-use", move || run(&woken, changed)).is_some() {
        *watch = Some(wake);
    }
}

/// Ends the watch as the app quits, and takes the virtual microphone away.
pub(super) fn stop_watching() {
    ENDED.store(true, Ordering::Release);
    if let Some(wake) = watch().take() {
        let _ = wake.send(());
    }
    #[cfg(target_os = "linux")]
    crate::platform::vmic::keep(None);
}

/// With the switch off and nothing of ours running, the thread is done. Asked
/// under the lock [`sync`] takes, so a switch turned on meanwhile either finds
/// the thread still going or starts a new one.
fn finished() -> bool {
    let mut watch = watch();
    if auto_start() || demand(|d| d.has_ours()) {
        return false;
    }
    *watch = None;
    true
}

fn run(woken: &Receiver<()>, wake: Sender<()>) {
    let mut uses = MicUse::new(move || {
        let _ = wake.send(());
    });
    let mut output: Option<String> = None;
    let mut was_in_use = false;
    loop {
        // Woken, or it's time: the rest of a burst says nothing new.
        let wait = demand(|d| d.look_in(Instant::now())).or(LOOK_EVERY);
        // Without an output nothing looks.
        let again = output.as_deref().and_then(|_| uses.look_again());
        let wait = wait.into_iter().chain(again).min();
        match wait {
            Some(wait) => {
                let _ = woken.recv_timeout(wait);
            }
            None => {
                let _ = woken.recv();
            }
        }
        while woken.try_recv().is_ok() {}
        if ENDED.load(Ordering::Acquire) {
            return;
        }
        let devices_changed = uses.devices_changed();
        if CHANGED.swap(false, Ordering::AcqRel) || devices_changed {
            let selection = outputs();
            output = recorded_output(&selection.devices, selection.output);
            #[cfg(target_os = "linux")]
            keep_source(output.as_deref());
        }
        let in_use = output.as_deref().is_some_and(|output| uses.in_use(output));
        #[cfg(target_os = "linux")]
        if in_use && !was_in_use {
            crate::platform::vmic::clear_kept();
        }
        look(in_use, in_use != was_in_use);
        was_in_use = in_use;
        if finished() {
            return;
        }
    }
}

/// Starts or stops the phone's microphone, if it's time to.
fn look(in_use: bool, changed: bool) {
    let phone = phone_to_start();
    let microphone = Webcam { running: phase() != Phase::Off, may_start: phone.is_ok(), watched: false };
    let now = Instant::now();
    let (act, waiting, explain) = demand(|d| {
        let act = if in_use {
            d.beat(now, microphone)
        } else {
            d.closed();
            d.tick(now, microphone)
        };
        (act, d.waiting(), act == Act::Nothing && d.explain(microphone))
    });
    if changed {
        tracing::debug!(in_use, "the microphone apps record the phone's from");
    }
    let why = if waiting { phone.err() } else { Some(WhyNot::Settled) };
    if let Some(why) = why.filter(|_| explain) {
        tracing::info!(
            reason = in_words(why),
            "an app records from the virtual microphone, and the phone's doesn't start for it"
        );
    }
    match (act, phone) {
        (Act::Start, Ok(phone)) => {
            tracing::info!("an app opened the virtual microphone: starting the phone's microphone");
            ask(phone);
        }
        (Act::Stop, _) => {
            tracing::info!("no app uses the virtual microphone any more: stopping the phone's microphone");
            end();
        }
        _ => {}
    }
}

/// The output the phone's microphone plays into, if apps can record from it.
/// Never speakers: their sound card's own microphone has nothing to do with them.
fn recorded_output(devices: &[AudioOutputDevice], output: Option<String>) -> Option<String> {
    let output = output?;
    devices.iter().any(|d| d.id == output && is_cable(&d.name)).then_some(output)
}

/// Has the virtual microphone there for apps to open while the switch is on
/// and it's the output.
#[cfg(target_os = "linux")]
fn keep_source(output: Option<&str>) {
    let channels = match output.filter(|_| auto_start()) {
        Some(VIRTUAL_MIC_MONO_ID) => Some(1),
        Some(VIRTUAL_MIC_ID) => Some(2),
        _ => None,
    };
    // The sound server restarted: what plays goes on in the new one.
    if crate::platform::vmic::keep(channels) {
        let playing = ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).upgrade();
        if let Some(sink) = playing {
            sink.restart();
        }
    }
}

/// The phone whose microphone may start by itself now.
fn phone_to_start() -> Result<DeviceId, WhyNot> {
    if !auto_start() {
        return Err(WhyNot::SwitchOff);
    }
    let chosen = chosen_phone();
    core_host::host().hub.read(|app| {
        phone_for_apps(&app.devices, chosen, |id| {
            app.matrices.get(id).and_then(|m| m.state("media.phone_mic")) == Some(FeatureState::Available)
        })
    })
}

/// The `chosen` phone if it's connected and allows its microphone, and no other: nobody pressed
/// anything here, so another phone's doesn't turn on. With none chosen yet, the first connected
/// one that allows it, which **Start** in Settings asks. Bluetooth alone can't carry the sound.
fn phone_for_apps(
    devices: &[DeviceView],
    chosen: Option<DeviceId>,
    allows: impl Fn(&DeviceId) -> bool,
) -> Result<DeviceId, WhyNot> {
    let chosen = chosen.filter(|id| devices.iter().any(|d| d.id == *id && !d.is_pc()));
    let near = || {
        devices.iter().filter(|d| !d.is_pc() && d.is_online() && chosen.is_none_or(|chosen| chosen == d.id))
    };
    let on_network =
        |d: &&DeviceView| !matches!(d.link, LinkState::Online { path: ConnectionPath::Bluetooth, .. });
    if let Some(phone) = near().filter(on_network).find(|d| allows(&d.id)) {
        return Ok(phone.id);
    }
    Err(if near().any(|d| on_network(&d)) {
        WhyNot::NotAllowed
    } else if near().next().is_some() {
        WhyNot::BluetoothOnly
    } else if chosen.is_some() {
        WhyNot::ChosenPhoneAway
    } else {
        WhyNot::NoPhone
    })
}

/// For the log. Nothing in it says which app or which phone.
fn in_words(why: WhyNot) -> &'static str {
    match why {
        WhyNot::NotAllowed => "the phone's microphone isn't allowed or available",
        WhyNot::Settled => "it was already started, stopped or declined since the app opened the microphone",
        other => other.as_str(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nectarlink_core::{DeviceInfo, DeviceKind, PairedDevice};

    fn device(n: u8, kind: DeviceKind, path: Option<ConnectionPath>) -> DeviceView {
        DeviceView::from(PairedDevice {
            id: DeviceId([n; 32]),
            info: DeviceInfo {
                name: format!("Device {n}"),
                kind,
                os: String::new(),
                os_ver: String::new(),
                model: None,
                accent: None,
                screen: None,
                install_id: None,
                app: None,
            },
            paired_at: i64::from(n),
            link: match path {
                Some(path) => LinkState::Online { path, rtt_ms: 3 },
                None => LinkState::Offline { last_seen: None },
            },
            can_wake: false,
            reconnect: true,
            removed_by_peer: false,
            bluetooth_only: false,
            bluetooth_only_there: false,
            can_be_bluetooth_only: false,
            sleeps: false,
            asleep: false,
            too_old: false,
        })
    }

    #[test]
    fn the_first_connected_phone_that_allows_it_starts() {
        let pc = device(1, DeviceKind::Desktop, Some(ConnectionPath::Lan));
        let away = device(2, DeviceKind::Phone, None);
        let bluetooth = device(3, DeviceKind::Phone, Some(ConnectionPath::Bluetooth));
        let near = device(4, DeviceKind::Phone, Some(ConnectionPath::Lan));
        let other = device(5, DeviceKind::Phone, Some(ConnectionPath::Lan));
        let all = [pc.clone(), away.clone(), bluetooth.clone(), near.clone(), other.clone()];

        assert_eq!(phone_for_apps(&all, None, |_| true), Ok(near.id));
        assert_eq!(phone_for_apps(&all, None, |id| *id == other.id), Ok(other.id));
        assert_eq!(phone_for_apps(&all, None, |_| false), Err(WhyNot::NotAllowed));
        assert_eq!(phone_for_apps(&[pc.clone(), bluetooth], None, |_| true), Err(WhyNot::BluetoothOnly));
        assert_eq!(phone_for_apps(&[pc, away], None, |_| true), Err(WhyNot::NoPhone));
    }

    #[test]
    fn only_the_chosen_phones_microphone_starts_by_itself() {
        let first = device(1, DeviceKind::Phone, Some(ConnectionPath::Lan));
        let chosen = device(2, DeviceKind::Phone, Some(ConnectionPath::Lan));
        let away = device(3, DeviceKind::Phone, None);
        let bluetooth = device(4, DeviceKind::Phone, Some(ConnectionPath::Bluetooth));
        let all = [first.clone(), chosen.clone(), away.clone(), bluetooth.clone()];

        assert_eq!(phone_for_apps(&all, Some(chosen.id), |_| true), Ok(chosen.id));
        assert_eq!(phone_for_apps(&all, Some(chosen.id), |id| *id == first.id), Err(WhyNot::NotAllowed));
        assert_eq!(phone_for_apps(&all, Some(away.id), |_| true), Err(WhyNot::ChosenPhoneAway));
        assert_eq!(phone_for_apps(&all, Some(bluetooth.id), |_| true), Err(WhyNot::BluetoothOnly));
        // One that's unpaired since is no choice.
        assert_eq!(phone_for_apps(&all, Some(DeviceId([9; 32])), |_| true), Ok(first.id));
    }

    #[test]
    fn speakers_are_never_watched() {
        let devices = || {
            let device = |id: &str, name: &str| AudioOutputDevice {
                id: id.into(),
                name: name.into(),
                is_default: false,
            };
            vec![
                device("spk", "Speakers (Realtek Audio)"),
                device("cable", "CABLE Input (VB-Audio Virtual Cable)"),
            ]
        };
        assert_eq!(recorded_output(&devices(), Some("cable".into())).as_deref(), Some("cable"));
        assert_eq!(recorded_output(&devices(), Some("spk".into())), None);
        // Unplugged or removed since.
        assert_eq!(recorded_output(&devices(), Some("gone".into())), None);
        assert_eq!(recorded_output(&devices(), None), None);
    }
}
