// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Starts the phone's camera when an app opens NectarLink Webcam and stops it
//! when the last one closes it (#1665), with the switch in Settings on.
//!
//! One thread sleeps on the camera's event ([`CameraWatch`]); when to act is
//! [`CameraDemand`]'s to say. The phone is asked exactly as with **Start
//! webcam**: it shows its request, or starts at once if its user chose that
//! for this PC.

use nectarlink_vcam::in_use::{CameraWatch, Woke};

use super::*;
use crate::camera_demand::{Act, CameraDemand, Webcam, WhyNot};

static DEMAND: Mutex<CameraDemand> = Mutex::new(CameraDemand::new());
/// The running watch and the camera it's for (`None`: the DirectShow camera).
static WATCH: Mutex<Option<Running>> = Mutex::new(None);
/// An app waits for a picture and the phone's camera is about to be started.
static ABOUT_TO_START: AtomicBool = AtomicBool::new(false);
/// The camera has said that an app uses it, since this app started.
static NOTICED: AtomicBool = AtomicBool::new(false);

struct Running {
    watch: Arc<CameraWatch>,
    channel: Option<CameraChannel>,
}

fn demand<T>(f: impl FnOnce(&mut CameraDemand) -> T) -> T {
    f(&mut DEMAND.lock().unwrap_or_else(|e| e.into_inner()))
}

fn running_watch() -> std::sync::MutexGuard<'static, Option<Running>> {
    WATCH.lock().unwrap_or_else(|e| e.into_inner())
}

/// The user, or a program they gave access, started or stopped the webcam.
pub(super) fn by_hand() {
    demand(CameraDemand::by_hand);
}

/// The phone went away while its camera ran, or was asked for.
pub(super) fn lost() {
    demand(CameraDemand::lost);
}

/// The user started the webcam: with the switch on, something may have kept it from
/// starting by itself, and an old camera file says nothing at all.
pub(super) fn started_by_hand() {
    if auto_start() {
        tracing::info!(
            use_noticed = noticed(),
            camera_file_updated = camera_was_updated(),
            "the webcam was started by hand while it may start by itself"
        );
    }
    by_hand();
}

/// Whether the camera has said that an app uses it: one from before 0.1.8 can't.
pub(super) fn noticed() -> bool {
    NOTICED.load(Ordering::Relaxed)
}

/// Whether the idle picture should already say the camera is starting.
pub(super) fn about_to_start() -> bool {
    ABOUT_TO_START.load(Ordering::Acquire)
}

/// Watches the camera if the switch is on, and lets go of one that's gone.
/// Called when the switch, the add-on or the running camera changes.
pub(super) fn sync() {
    let camera = state(|s| s.vcam_handle.as_ref().map(|handle| handle.channel().cloned()));
    let mut running = running_watch();
    if let Some(current) = running.as_ref() {
        if camera.as_ref() == Some(&current.channel) {
            // The thread ends by itself with the switch off, once a camera it
            // started has stopped.
            current.watch.poke();
            return;
        }
        current.watch.close();
        *running = None;
    }
    let Some(channel) = camera.filter(|_| auto_start()) else { return };
    let watch = match CameraWatch::new(channel.as_ref()) {
        Ok(watch) => Arc::new(watch),
        Err(error) => {
            tracing::warn!(%error, "can't watch the virtual camera; the webcam won't start by itself");
            return;
        }
    };
    let watched = watch.clone();
    let directshow = channel.is_none();
    if nectarlink_core::threads::spawn("webcam-in-use", move || run(&watched, directshow)).is_some() {
        *running = Some(Running { watch, channel });
    }
}

/// Ends the watch as the app quits, leaving the webcam to [`shutdown`].
pub(super) fn stop_watching() {
    demand(CameraDemand::end);
    if let Some(running) = running_watch().take() {
        running.watch.close();
    }
}

/// With the switch off and nothing of ours running, the thread is done. Asked
/// under the lock [`sync`] takes, so a switch turned on meanwhile either finds
/// this watch still going or starts a new one.
fn finished(watch: &Arc<CameraWatch>) -> bool {
    let mut running = running_watch();
    if auto_start() || demand(|d| d.has_ours()) {
        return false;
    }
    if running.as_ref().is_some_and(|current| Arc::ptr_eq(&current.watch, watch)) {
        *running = None;
    }
    true
}

fn run(watch: &Arc<CameraWatch>, directshow: bool) {
    loop {
        let woke = watch.wait(demand(|d| d.look_in(Instant::now())));
        if woke == Woke::Closed {
            break;
        }
        if woke == Woke::InUse && !NOTICED.swap(true, Ordering::Relaxed) {
            // It's the new camera: Settings has nothing to say about an old one.
            core_host::host().hub.changed(Changes::WEBCAM);
        }
        let phone = phone_to_start();
        let webcam = Webcam {
            running: matches!(phase(), Phase::Asking { .. } | Phase::Streaming { .. }),
            may_start: phone.is_ok(),
            watched: crate::camera_window::is_open(),
        };
        let now = Instant::now();
        let (act, waiting, explain) = demand(|d| {
            let act = if woke == Woke::InUse { d.beat(now, webcam) } else { d.tick(now, webcam) };
            (act, d.waiting(), act == Act::Nothing && d.explain(webcam))
        });
        let why = if waiting { phone.err() } else { Some(WhyNot::Settled) };
        if let Some(why) = why.filter(|_| explain) {
            tracing::info!(
                reason = why.as_str(),
                "an app has the virtual camera open, and the phone's camera doesn't start for it"
            );
        }
        let about = waiting && webcam.may_start;
        let was_about = ABOUT_TO_START.swap(about, Ordering::AcqRel);
        match (act, phone) {
            (Act::Start, Ok(phone)) => {
                tracing::info!("an app opened the virtual camera: starting the phone's camera");
                start_source(Some(phone), true);
            }
            (Act::Stop, _) => {
                tracing::info!("no app uses the virtual camera any more: stopping the webcam");
                stop_source();
            }
            _ if webcam.running => {}
            _ => {
                if woke == Woke::InUse && waiting && directshow {
                    // The DirectShow camera reads a mapping that only the app makes.
                    mapping();
                }
                if was_about != about || (woke == Woke::InUse && waiting) {
                    refresh_idle_frame();
                }
            }
        }
        if finished(watch) {
            ABOUT_TO_START.store(false, Ordering::Release);
            return;
        }
    }
    // The camera is gone (the add-on was removed), and no app is left to close it.
    let mut running = running_watch();
    if running.as_ref().is_some_and(|current| Arc::ptr_eq(&current.watch, watch)) {
        *running = None;
    }
    drop(running);
    ABOUT_TO_START.store(false, Ordering::Release);
    if demand(CameraDemand::end) {
        stop_source();
    }
}

/// The phone whose camera may start by itself now: the switch is on, the
/// source is the phone's camera, and the phone is connected and allows it.
fn phone_to_start() -> Result<DeviceId, WhyNot> {
    if !auto_start() {
        return Err(WhyNot::SwitchOff);
    }
    if effective_source() != Source::Camera {
        return Err(WhyNot::OtherSource);
    }
    let preferred = state(|s| s.preferred_phone);
    let (phone, allowed) = core_host::host().hub.read(|app| -> Result<(DeviceId, bool), WhyNot> {
        let phone = phone_for_auto_start(&app.devices, preferred)?;
        let allowed = app.matrices.get(&phone).and_then(|m| m.state("camera.webcam"));
        Ok((phone, allowed == Some(FeatureState::Available)))
    })?;
    // Bluetooth alone can't carry video.
    if crate::bridge::app::on_bluetooth(phone) {
        return Err(WhyNot::BluetoothOnly);
    }
    if allowed { Ok(phone) } else { Err(WhyNot::NotAllowed) }
}

/// The chosen phone if it's connected. **Start webcam** falls back to another
/// one that is, but nobody pressed anything here, so another phone's camera
/// doesn't turn on. With none chosen yet, the one **Start webcam** would use.
fn phone_for_auto_start(
    devices: &[crate::state::DeviceView],
    preferred: Option<DeviceId>,
) -> Result<DeviceId, WhyNot> {
    let chosen = preferred.filter(|id| devices.iter().any(|d| d.id == *id && !d.is_pc()));
    crate::state::phone_to_use(devices, chosen)
        .filter(|d| d.is_online() && chosen.is_none_or(|id| id == d.id))
        .map(|d| d.id)
        .ok_or(if chosen.is_some() { WhyNot::ChosenPhoneAway } else { WhyNot::NoPhone })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::DeviceView;
    use nectarlink_core::{ConnectionPath, DeviceInfo, DeviceKind, LinkState, PairedDevice};

    #[test]
    fn only_the_chosen_phones_camera_starts_by_itself() {
        let device = |n: u8, kind: DeviceKind, online: bool| {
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
                link: if online {
                    LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 3 }
                } else {
                    LinkState::Offline { last_seen: None }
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
        };
        let pc = device(1, DeviceKind::Desktop, true);
        let away = device(2, DeviceKind::Phone, false);
        let near = device(3, DeviceKind::Phone, true);
        let other = device(4, DeviceKind::Phone, true);
        let all = [pc.clone(), away.clone(), near.clone(), other.clone()];

        assert_eq!(phone_for_auto_start(&all, Some(other.id)), Ok(other.id));
        // The chosen phone is away: another one's camera doesn't turn on.
        assert_eq!(phone_for_auto_start(&all, Some(away.id)), Err(WhyNot::ChosenPhoneAway));
        // None chosen, or the chosen one was removed: as with Start webcam.
        assert_eq!(phone_for_auto_start(&all, None), Ok(near.id));
        assert_eq!(phone_for_auto_start(&all, Some(DeviceId([9; 32]))), Ok(near.id));
        assert_eq!(phone_for_auto_start(&[pc, away], None), Err(WhyNot::NoPhone));
    }
}
