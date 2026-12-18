// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows Bluetooth A2DP Sink via WinRT `AudioPlaybackConnection` (Windows 10
//! 2004+ / Windows 11).
//!
//! While enabled, this registers an `AudioPlaybackConnection` for each paired
//! Bluetooth A2DP source (phones), calls `Start()` so the phone can connect
//! from its Bluetooth menu anytime, and actively `Open()`s a connection so the
//! laptop immediately acts as the phone's Bluetooth speaker.

use std::{
    collections::{HashMap, HashSet},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use windows::{
    Devices::Enumeration::DeviceInformation,
    Foundation::TypedEventHandler,
    Media::Audio::{
        AudioPlaybackConnection, AudioPlaybackConnectionOpenResultStatus, AudioPlaybackConnectionState,
    },
    core::{HSTRING, IInspectable},
};

use crate::{
    bt_audio_sink::{self as sink, Facts, SinkStatus},
    core_host,
};

const POLL_IDLE: Duration = Duration::from_secs(5);
const POLL_CONNECTED: Duration = Duration::from_secs(15);
const OPEN_RETRY: Duration = Duration::from_secs(15);

static STARTED: AtomicBool = AtomicBool::new(false);

struct Entry {
    name: String,
    conn: AudioPlaybackConnection,
    started: bool,
}

impl Entry {
    fn is_opened(&self) -> bool {
        self.conn.State().ok() == Some(AudioPlaybackConnectionState::Opened)
    }

    fn close(self) {
        let _ = self.conn.Close();
    }
}

/// Starts the background A2DP sink thread once.
pub fn start() {
    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    if let Err(error) = std::thread::Builder::new().name("bt-audio-sink".into()).spawn(run_loop) {
        tracing::warn!(%error, "couldn't start Bluetooth audio sink thread");
    }
}

fn run_loop() {
    let mut entries: HashMap<String, Entry> = HashMap::new();
    let mut last_open_try: Option<Instant> = None;

    loop {
        if !sink::is_active() {
            close_all(&mut entries);
            last_open_try = None;
            sink::report(SinkStatus::Off);
            let _ = sink::sleep(POLL_IDLE);
            continue;
        }

        let radio = crate::platform::radios::read().1;
        if radio == Some(false) {
            close_all(&mut entries);
            last_open_try = None;
            sink::report(SinkStatus::BluetoothOff);
            let _ = sink::sleep(POLL_IDLE);
            continue;
        }

        let sources = paired_a2dp_sources().unwrap_or_default();
        reconcile_entries(&mut entries, &sources);

        let requested_name = requested_phone_name();
        if let Some(ref target) = requested_name
            && let Some(opened) = find_opened(&entries)
            && !opened.trim().eq_ignore_ascii_case(target.trim())
            && entries.values().any(|e| e.name.trim().eq_ignore_ascii_case(target.trim()))
        {
            close_all(&mut entries);
            reconcile_entries(&mut entries, &sources);
            last_open_try = None;
        }

        let mut connected_name = find_opened(&entries);
        let should_try_open = connected_name.is_none()
            && !entries.is_empty()
            && last_open_try.is_none_or(|t| t.elapsed() >= OPEN_RETRY);

        if should_try_open {
            last_open_try = Some(Instant::now());
            let preferred = known_phone_names();
            let order = prioritized_ids(&entries, requested_name.as_deref(), &preferred);
            for id in order {
                if !sink::is_active() {
                    break;
                }
                if let Some(entry) = entries.get(&id) {
                    if !entry.started {
                        continue;
                    }
                    match entry.conn.Open() {
                        Ok(res)
                            if res.Status().ok()
                                == Some(AudioPlaybackConnectionOpenResultStatus::Success) =>
                        {
                            tracing::info!(device = %entry.name, "Bluetooth A2DP sink opened");
                            connected_name = Some(entry.name.clone());
                            break;
                        }
                        Ok(res) => {
                            tracing::debug!(
                                device = %entry.name,
                                status = ?res.Status().ok(),
                                "Bluetooth A2DP sink open didn't connect"
                            );
                        }
                        Err(error) => {
                            tracing::debug!(device = %entry.name, %error, "Bluetooth A2DP sink open failed");
                        }
                    }
                }
            }
        }

        if connected_name.is_none() {
            connected_name = find_opened(&entries);
        }

        let status = sink::status_of(&Facts {
            enabled: true,
            radio_on: radio,
            paired_sources: sources.len(),
            connected_device: connected_name.as_deref(),
        });
        let is_connected = matches!(status, SinkStatus::Connected(_));
        sink::report(status);

        let wait = if is_connected { POLL_CONNECTED } else { POLL_IDLE };
        let poked = sink::sleep(wait);
        if poked {
            last_open_try = None;
        }
    }
}

fn close_all(entries: &mut HashMap<String, Entry>) {
    for (_, entry) in entries.drain() {
        entry.close();
    }
}

fn find_opened(entries: &HashMap<String, Entry>) -> Option<String> {
    entries.values().find(|e| e.is_opened()).map(|e| e.name.clone())
}

fn reconcile_entries(entries: &mut HashMap<String, Entry>, sources: &[(String, String)]) {
    let live: HashSet<&str> = sources.iter().map(|(id, _)| id.as_str()).collect();
    let stale: Vec<String> = entries.keys().filter(|k| !live.contains(k.as_str())).cloned().collect();
    for id in stale {
        if let Some(entry) = entries.remove(&id) {
            entry.close();
        }
    }

    for (id, name) in sources {
        if let Some(existing) = entries.get_mut(id) {
            if existing.name != *name {
                existing.name.clone_from(name);
            }
            continue;
        }
        match AudioPlaybackConnection::TryCreateFromId(&HSTRING::from(id.as_str())) {
            Ok(conn) => {
                let handler = TypedEventHandler::<AudioPlaybackConnection, IInspectable>::new(|_, _| {
                    sink::poke();
                    Ok(())
                });
                let _ = conn.StateChanged(&handler);
                let started = match conn.Start() {
                    Ok(()) => true,
                    Err(error) => {
                        tracing::debug!(device = %name, %error, "AudioPlaybackConnection::Start failed");
                        false
                    }
                };
                entries.insert(id.clone(), Entry { name: name.clone(), conn, started });
            }
            Err(error) => {
                tracing::debug!(device = %name, %error, "AudioPlaybackConnection::TryCreateFromId failed");
            }
        }
    }
}

/// Enumerates paired Windows Bluetooth devices that support A2DP audio playback to this PC.
fn paired_a2dp_sources() -> windows::core::Result<Vec<(String, String)>> {
    let selector = AudioPlaybackConnection::GetDeviceSelector()?;
    let devices = DeviceInformation::FindAllAsyncAqsFilter(&selector)?.join()?;
    let mut out = Vec::new();
    for i in 0..devices.Size()? {
        let Ok(info) = devices.GetAt(i) else { continue };
        let Ok(id) = info.Id() else { continue };
        let name = info.Name().map(|n| n.to_string_lossy()).unwrap_or_default();
        out.push((id.to_string_lossy(), name));
    }
    Ok(out)
}

fn requested_phone_name() -> Option<String> {
    let id = sink::requested_device()?;
    core_host::try_host().and_then(|host| {
        host.hub.read(|s| s.devices.iter().find(|d| d.id == id).map(|d| d.info.name.clone()))
    })
}

fn known_phone_names() -> Vec<String> {
    core_host::try_host()
        .map(|host| host.hub.read(|s| s.devices.iter().map(|d| d.info.name.clone()).collect()))
        .unwrap_or_default()
}

/// Orders paired A2DP devices: explicitly requested phone first, then other
/// paired NectarLink phones, then remaining paired A2DP devices.
fn prioritized_ids(
    entries: &HashMap<String, Entry>,
    requested: Option<&str>,
    known_names: &[String],
) -> Vec<String> {
    let mut ranked: Vec<(u8, &str, String)> = entries
        .iter()
        .map(|(id, e)| {
            let prio = if requested.is_some_and(|r| r.trim().eq_ignore_ascii_case(e.name.trim())) {
                0
            } else if known_names.iter().any(|n| n.trim().eq_ignore_ascii_case(e.name.trim())) {
                1
            } else {
                2
            };
            (prio, e.name.as_str(), id.clone())
        })
        .collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    ranked.into_iter().map(|(_, _, id)| id).collect()
}
