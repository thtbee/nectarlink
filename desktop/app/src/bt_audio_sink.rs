// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows Bluetooth A2DP Sink: lets this PC act as a Bluetooth speaker for a
//! paired phone via WinRT `AudioPlaybackConnection`, with no phone approval
//! prompt or Developer options needed.

#![cfg_attr(not(windows), allow(dead_code))]

use std::{
    sync::{
        Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use nectarlink_core::DeviceId;

use crate::{core_host, state::Changes};

static MODE_ENABLED: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static REQUESTED_DEVICE: Mutex<Option<DeviceId>> = Mutex::new(None);

/// Where the Bluetooth speaker (A2DP sink) stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SinkStatus {
    /// The switch is off.
    Off,
    /// This PC has no Bluetooth adapter.
    NoAdapter,
    /// Bluetooth is off on this PC.
    BluetoothOff,
    /// No audio-capable phone is paired in Windows Bluetooth settings.
    NotPaired,
    /// Listening for a paired phone to connect as a Bluetooth speaker.
    Waiting,
    /// Actively receiving audio from a paired phone (with its Bluetooth name).
    Connected(String),
}

impl SinkStatus {
    /// The status code QML and logs use.
    pub fn as_str(&self) -> &'static str {
        match self {
            SinkStatus::Off => "off",
            SinkStatus::NoAdapter => "no_adapter",
            SinkStatus::BluetoothOff => "bt_off",
            SinkStatus::NotPaired => "not_paired",
            SinkStatus::Waiting => "waiting",
            SinkStatus::Connected(_) => "connected",
        }
    }

    /// The connected device's name, if connected.
    pub fn device_name(&self) -> &str {
        match self {
            SinkStatus::Connected(name) => name.as_str(),
            _ => "",
        }
    }
}

/// Inputs that decide [`SinkStatus`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts<'a> {
    pub enabled: bool,
    pub radio_on: Option<bool>,
    pub paired_sources: usize,
    pub connected_device: Option<&'a str>,
}

/// Pure status resolution from `facts`.
pub fn status_of(facts: &Facts<'_>) -> SinkStatus {
    if !facts.enabled {
        return SinkStatus::Off;
    }
    if let Some(name) = facts.connected_device {
        return SinkStatus::Connected(name.to_owned());
    }
    match facts.radio_on {
        Some(false) => return SinkStatus::BluetoothOff,
        None if facts.paired_sources == 0 => return SinkStatus::NoAdapter,
        _ => {}
    }
    if facts.paired_sources == 0 { SinkStatus::NotPaired } else { SinkStatus::Waiting }
}

static POKED: Mutex<bool> = Mutex::new(false);
static WAKE: Condvar = Condvar::new();

/// Wakes the worker loop immediately (toggle flipped, state changed, or Settings opened).
pub fn poke() {
    *POKED.lock().unwrap_or_else(|e| e.into_inner()) = true;
    WAKE.notify_all();
}

/// Blocks up to `wait`, returning early if [`poke`]d. Returns whether it was poked.
pub fn sleep(wait: Duration) -> bool {
    let poked = POKED.lock().unwrap_or_else(|e| e.into_inner());
    let (mut poked, _) = WAKE.wait_timeout_while(poked, wait, |p| !*p).unwrap_or_else(|e| e.into_inner());
    std::mem::take(&mut *poked)
}

/// Publishes `status` to UI state and logs transitions.
pub fn report(status: SinkStatus) {
    let mut changed = false;
    let code = status.as_str();
    if let Some(host) = core_host::try_host() {
        host.hub.update(|s| {
            if s.bt_audio_sink.as_ref() == Some(&status) {
                return Changes::NONE;
            }
            s.bt_audio_sink = Some(status);
            changed = true;
            Changes::STATUS | Changes::MEDIA
        });
    }
    if changed {
        tracing::info!(state = code, "Bluetooth audio sink");
    }
}

/// Whether Settings has Bluetooth speaker (A2DP) mode enabled.
pub fn is_mode_enabled() -> bool {
    MODE_ENABLED.load(Ordering::Relaxed)
}

/// Whether the A2DP sink connection is currently requested active.
pub fn is_active() -> bool {
    MODE_ENABLED.load(Ordering::Relaxed) && ACTIVE.load(Ordering::Relaxed)
}

/// Enables or disables Bluetooth speaker (A2DP) mode from Settings.
/// Turning mode on stops any active Wi-Fi Phone sound stream and activates
/// A2DP; turning it off disconnects.
pub fn set_enabled(on: bool) {
    MODE_ENABLED.store(on, Ordering::Relaxed);
    if on && let Some(id) = crate::phone_sound::target() {
        crate::phone_sound::set_on(id, false);
    }
    set_active_for(None, on);
}

/// The phone explicitly requested from Home's Phone sound toggle, if any.
pub fn requested_device() -> Option<DeviceId> {
    *REQUESTED_DEVICE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Toggles the active A2DP sink connection, optionally targeting `device`
/// (used by Home's Phone sound button while Bluetooth speaker mode is enabled).
pub fn set_active_for(device: Option<DeviceId>, on: bool) {
    let mut req = REQUESTED_DEVICE.lock().unwrap_or_else(|e| e.into_inner());
    let next_req = if on { device } else { None };
    let device_changed = *req != next_req;
    *req = next_req;
    drop(req);

    let prev = ACTIVE.swap(on, Ordering::Relaxed);
    if prev != on || (on && device_changed) {
        poke();
        if let Some(host) = core_host::try_host() {
            host.hub.update(|_| Changes::MEDIA);
        }
    }
}

/// State reported to Home's Phone sound toggle while A2DP mode is enabled.
pub fn phone_sound_state(device_id: Option<DeviceId>) -> &'static str {
    if !is_active() {
        return "off";
    }
    let req = requested_device();
    if let (Some(req_id), Some(dev_id)) = (req, device_id)
        && req_id != dev_id
    {
        return "off";
    }
    let (connected, hw_name) = core_host::try_host()
        .map(|host| {
            host.hub.read(|s| {
                let conn = match s.bt_audio_sink.as_ref() {
                    Some(SinkStatus::Connected(name)) => Some(name.clone()),
                    _ => None,
                };
                // Compare against the phone's hardware/Bluetooth name (`info.name`),
                // not the user's NectarLink nickname (`name_of()`).
                let hw = device_id
                    .and_then(|id| s.devices.iter().find(|d| d.id == id))
                    .map(|d| d.info.name.clone());
                (conn, hw)
            })
        })
        .unwrap_or((None, None));
    if req.is_some() && req == device_id {
        return "playing";
    }
    match (connected.as_deref(), hw_name.as_deref()) {
        (Some(conn), Some(hw)) if !conn.trim().eq_ignore_ascii_case(hw.trim()) => "off",
        _ => "playing",
    }
}

/// Starts the background A2DP sink worker (once).
pub fn start() {
    #[cfg(windows)]
    crate::platform::bt_audio_sink::start();
}

/// Turns Bluetooth on (if off) and wakes the sink worker.
pub fn turn_on() {
    #[cfg(windows)]
    {
        let _ = std::thread::Builder::new().name("bt-sink-on".into()).spawn(|| {
            if crate::platform::radios::read().1 == Some(false)
                && let Err(error) = crate::platform::radios::set(None, Some(true))
            {
                tracing::warn!(%error, "couldn't turn Bluetooth on for A2DP sink");
            }
            poke();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_off_beats_everything() {
        assert_eq!(
            status_of(&Facts {
                enabled: false,
                radio_on: Some(true),
                paired_sources: 2,
                connected_device: Some("Pixel"),
            }),
            SinkStatus::Off
        );
    }

    #[test]
    fn status_connected_reports_device_name() {
        let s = status_of(&Facts {
            enabled: true,
            radio_on: Some(true),
            paired_sources: 1,
            connected_device: Some("Galaxy S24"),
        });
        assert_eq!(s, SinkStatus::Connected("Galaxy S24".into()));
        assert_eq!(s.as_str(), "connected");
        assert_eq!(s.device_name(), "Galaxy S24");
    }

    #[test]
    fn status_distinguishes_no_adapter_bt_off_not_paired_waiting() {
        assert_eq!(
            status_of(&Facts {
                enabled: true,
                radio_on: Some(false),
                paired_sources: 1,
                connected_device: None
            }),
            SinkStatus::BluetoothOff
        );
        assert_eq!(
            status_of(&Facts { enabled: true, radio_on: None, paired_sources: 0, connected_device: None }),
            SinkStatus::NoAdapter
        );
        assert_eq!(
            status_of(&Facts {
                enabled: true,
                radio_on: Some(true),
                paired_sources: 0,
                connected_device: None
            }),
            SinkStatus::NotPaired
        );
        assert_eq!(
            status_of(&Facts {
                enabled: true,
                radio_on: Some(true),
                paired_sources: 1,
                connected_device: None
            }),
            SinkStatus::Waiting
        );
        // Unknown radio state with paired sources still waits rather than claiming no adapter.
        assert_eq!(
            status_of(&Facts { enabled: true, radio_on: None, paired_sources: 1, connected_device: None }),
            SinkStatus::Waiting
        );
    }

    #[test]
    fn mode_and_active_flags_drive_phone_sound_state() {
        let phone_a = DeviceId([1; 32]);
        let phone_b = DeviceId([2; 32]);

        set_enabled(false);
        assert!(!is_mode_enabled());
        assert!(!is_active());
        assert_eq!(phone_sound_state(Some(phone_a)), "off");

        set_enabled(true);
        assert!(is_mode_enabled());
        assert!(is_active());
        assert_eq!(phone_sound_state(Some(phone_a)), "playing");

        // Selecting phone B from Home targets B and shows A as off.
        set_active_for(Some(phone_b), true);
        assert_eq!(requested_device(), Some(phone_b));
        assert_eq!(phone_sound_state(Some(phone_a)), "off");
        assert_eq!(phone_sound_state(Some(phone_b)), "playing");

        // Pausing from Home turns active off while keeping Settings mode enabled.
        set_active_for(Some(phone_b), false);
        assert!(is_mode_enabled());
        assert!(!is_active());
        assert_eq!(requested_device(), None);
        assert_eq!(phone_sound_state(Some(phone_b)), "off");

        set_enabled(false);
    }
}
