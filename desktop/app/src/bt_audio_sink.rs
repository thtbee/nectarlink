// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows Bluetooth A2DP Sink: lets this PC act as a Bluetooth speaker for a
//! paired phone via WinRT `AudioPlaybackConnection`, with no phone approval
//! prompt or Developer options needed.

use std::{
    sync::{
        Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use crate::{core_host, state::Changes};

static MODE_ENABLED: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);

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
/// Turning mode on also activates the connection; turning it off disconnects.
pub fn set_enabled(on: bool) {
    MODE_ENABLED.store(on, Ordering::Relaxed);
    set_active(on);
}

/// Toggles the active A2DP sink connection (used by Home's Phone sound button
/// while Bluetooth speaker mode is enabled).
pub fn set_active(on: bool) {
    let prev = ACTIVE.swap(on, Ordering::Relaxed);
    if prev != on {
        poke();
        if let Some(host) = core_host::try_host() {
            host.hub.update(|_| Changes::MEDIA);
        }
    }
}

/// State reported to Home's Phone sound toggle while A2DP mode is enabled.
pub fn phone_sound_state(device_name: Option<&str>) -> &'static str {
    if !is_active() {
        return "off";
    }
    let connected = core_host::try_host().and_then(|host| {
        host.hub.read(|s| match s.bt_audio_sink.as_ref() {
            Some(SinkStatus::Connected(name)) => Some(name.clone()),
            _ => None,
        })
    });
    match (connected.as_deref(), device_name) {
        (Some(conn), Some(dev)) if !conn.trim().eq_ignore_ascii_case(dev.trim()) => "off",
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
        set_enabled(false);
        assert!(!is_mode_enabled());
        assert!(!is_active());
        assert_eq!(phone_sound_state(Some("Pejollah")), "off");

        set_enabled(true);
        assert!(is_mode_enabled());
        assert!(is_active());
        assert_eq!(phone_sound_state(Some("Pejollah")), "playing");

        // Pausing from Home turns active off while keeping Settings mode enabled.
        set_active(false);
        assert!(is_mode_enabled());
        assert!(!is_active());
        assert_eq!(phone_sound_state(Some("Pejollah")), "off");

        set_active(true);
        assert!(is_active());
        assert_eq!(phone_sound_state(Some("Pejollah")), "playing");

        set_enabled(false);
    }
}
