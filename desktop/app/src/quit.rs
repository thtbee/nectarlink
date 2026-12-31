// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What quitting NectarLink would cut off (#814).
//!
//! Every way to quit (the keyboard, Settings, the palette, the tray, the
//! Island, the macOS app menu) asks the same question: with nothing live it
//! quits at once, otherwise one sheet lists what would stop. This gathers that
//! list; `QuitFlow.qml` words it and decides.

use nectarlink_core::{DeviceId, Direction, LinkState, Transfer, TransferState};
use serde::Serialize;

use crate::core_host;

/// One thing that stops when NectarLink quits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Live {
    /// Files still going to a device, or coming from one.
    Sending {
        device: String,
        files: usize,
    },
    Receiving {
        device: String,
        files: usize,
    },
    /// A phone call's sound on this PC's speakers and microphone.
    CallAudio,
    /// A phone watching this PC's screen.
    SharingScreen {
        device: String,
    },
    /// A phone's screen (or its apps) open on this PC, recorded or not.
    Mirroring {
        device: String,
    },
    Recording {
        device: String,
    },
    /// A phone's camera in use as this PC's webcam.
    Webcam {
        device: String,
    },
    /// A phone's microphone in use as this PC's.
    PhoneMic {
        device: String,
    },
    /// A phone's sound playing here.
    PhoneSound {
        device: String,
    },
    /// This PC's sound playing on a phone.
    PcSound {
        device: String,
    },
    /// A phone that's a game controller here.
    Gamepad {
        device: String,
    },
    /// An adb command on a phone, such as an install.
    AdbCommand {
        device: String,
    },
    /// An update downloading or installing.
    Update,
}

/// Transfers that quitting would cut off, one entry per device and
/// direction, in the order they're listed. A paused transfer is kept for
/// later, and one still asking to be accepted hasn't started, so neither
/// counts. Queued sends to an offline phone are kept across a restart, and
/// aren't transfers yet.
pub fn live_transfers<'a>(
    transfers: impl IntoIterator<Item = &'a Transfer>,
    name_of: impl Fn(&DeviceId) -> String,
) -> Vec<Live> {
    let mut out: Vec<(Direction, DeviceId, usize)> = Vec::new();
    for t in transfers {
        if !matches!(t.state, TransferState::Waiting | TransferState::Running) {
            continue;
        }
        let files = t.files.max(1);
        match out.iter_mut().find(|(d, id, _)| *d == t.direction && *id == t.device) {
            Some((_, _, n)) => *n += files,
            None => out.push((t.direction, t.device, files)),
        }
    }
    out.into_iter()
        .map(|(direction, id, files)| {
            let device = name_of(&id);
            match direction {
                Direction::Outgoing => Live::Sending { device, files },
                Direction::Incoming => Live::Receiving { device, files },
            }
        })
        .collect()
}

/// Phone screens open on this PC, one entry per phone: a recording one says
/// so, since quitting ends the recording too.
pub fn live_mirrors(
    windows: impl IntoIterator<Item = (DeviceId, bool)>,
    name_of: impl Fn(&DeviceId) -> String,
) -> Vec<Live> {
    let mut phones: Vec<(DeviceId, bool)> = Vec::new();
    for (device, recording) in windows {
        match phones.iter_mut().find(|(id, _)| *id == device) {
            Some((_, r)) => *r |= recording,
            None => phones.push((device, recording)),
        }
    }
    phones
        .into_iter()
        .map(|(id, recording)| {
            let device = name_of(&id);
            if recording { Live::Recording { device } } else { Live::Mirroring { device } }
        })
        .collect()
}

/// Whether a closed main window can keep NectarLink running in the tray (the
/// menu bar on macOS). Windows and macOS always have one; on Linux it's up to
/// the desktop, and without one closing the window quits.
pub fn has_tray() -> bool {
    #[cfg(target_os = "linux")]
    {
        crate::platform::tray::is_tray_available()
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

/// The phone that plays this PC's sound: the one that asked for it while it's
/// here, else the first online one, as the stream picks it.
pub fn pc_sound_phone(
    streaming: bool,
    target: Option<DeviceId>,
    devices: impl IntoIterator<Item = (DeviceId, bool)>,
) -> Option<DeviceId> {
    if !streaming {
        return None;
    }
    let online: Vec<DeviceId> =
        devices.into_iter().filter(|(_, online)| *online).map(|(device, _)| device).collect();
    target.filter(|phone| online.contains(phone)).or_else(|| online.first().copied())
}

/// Sound going between this PC and a phone: its microphone used here, its
/// sound played here, and this PC's sound played there.
pub fn live_sound(
    mic: Option<DeviceId>,
    phone_sound: Option<DeviceId>,
    pc_sound: Option<DeviceId>,
    name_of: impl Fn(&DeviceId) -> String,
) -> Vec<Live> {
    let mut out = Vec::new();
    out.extend(mic.map(|id| Live::PhoneMic { device: name_of(&id) }));
    out.extend(phone_sound.map(|id| Live::PhoneSound { device: name_of(&id) }));
    out.extend(pc_sound.map(|id| Live::PcSound { device: name_of(&id) }));
    out
}

/// Everything live right now. `update_busy` comes from the controller, which
/// tracks the update's download and install.
pub fn gather(update_busy: bool) -> Vec<Live> {
    let hub = &core_host::host().hub;
    let name_of = |id: &DeviceId| hub.read(|s| s.name_of(id)).unwrap_or_else(|| id.short());

    let mut live = live_transfers(
        &hub.read(|s| s.transfers.iter().map(|t| t.transfer.clone()).collect::<Vec<_>>()),
        name_of,
    );
    if matches!(crate::call_audio::phase(), crate::call_audio::Phase::Live(_)) {
        live.push(Live::CallAudio);
    }
    if let Some(peer) = crate::pc_mirror::active_peer() {
        live.push(Live::SharingScreen { device: name_of(&peer) });
    }
    let showing = crate::mirror::windows()
        .into_iter()
        .filter(|(_, shown)| shown.phase == crate::mirror::Phase::Showing)
        .map(|(window, _)| (window.device, crate::mirror::is_recording(&window)));
    live.extend(live_mirrors(showing, name_of));
    if let crate::webcam::Phase::Streaming { source, device, .. } = crate::webcam::phase() {
        let label = device.map(|d| name_of(&d)).unwrap_or_else(|| source.quit_label());
        live.push(Live::Webcam { device: label });
    }
    let mic = match crate::phone_mic::phase() {
        crate::phone_mic::Phase::Live(phone) => Some(phone),
        _ => None,
    };
    let phone_sound = crate::phone_sound::target().filter(crate::phone_sound::playing);
    let pc_sound = hub.read(|s| {
        pc_sound_phone(
            crate::pc_audio_stream::is_enabled(),
            crate::pc_audio_stream::target(),
            s.devices.iter().map(|d| (d.id, matches!(d.link, LinkState::Online { .. }))),
        )
    });
    live.extend(live_sound(mic, phone_sound, pc_sound, name_of));
    live.extend(crate::gamepad::plugged_in().iter().map(|phone| Live::Gamepad { device: name_of(phone) }));
    live.extend(
        crate::adb_commands::running_on().iter().map(|phone| Live::AdbCommand { device: name_of(phone) }),
    );
    if update_busy {
        live.push(Live::Update);
    }
    live
}

/// [`gather`] as the JSON array `QuitFlow.qml` reads.
pub fn gather_json(update_busy: bool) -> String {
    serde_json::to_string(&gather(update_busy)).unwrap_or_else(|_| "[]".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(n: u8) -> DeviceId {
        DeviceId([n; 32])
    }

    fn name(id: &DeviceId) -> String {
        if *id == device(1) { "Pixel 9".into() } else { "Galaxy".into() }
    }

    fn transfer(
        id: &str,
        dev: DeviceId,
        direction: Direction,
        files: usize,
        state: TransferState,
    ) -> Transfer {
        Transfer {
            id: id.into(),
            device: dev,
            direction,
            names: Vec::new(),
            files,
            total: 0,
            done: 0,
            reading: None,
            state,
            recording: false,
            markers: Vec::new(),
            open_on_arrival: false,
            share_on_arrival: false,
        }
    }

    #[test]
    fn running_and_waiting_transfers_are_live_per_device_and_direction() {
        let transfers = [
            transfer("a", device(1), Direction::Outgoing, 1, TransferState::Running),
            transfer("b", device(1), Direction::Incoming, 2, TransferState::Waiting),
            transfer("c", device(1), Direction::Outgoing, 3, TransferState::Waiting),
            transfer("d", device(2), Direction::Incoming, 1, TransferState::Running),
        ];
        assert_eq!(
            live_transfers(&transfers, name),
            vec![
                Live::Sending { device: "Pixel 9".into(), files: 4 },
                Live::Receiving { device: "Pixel 9".into(), files: 2 },
                Live::Receiving { device: "Galaxy".into(), files: 1 },
            ]
        );
    }

    #[test]
    fn finished_paused_and_unaccepted_transfers_are_not_live() {
        let transfers = [
            transfer("a", device(1), Direction::Outgoing, 1, TransferState::Paused),
            transfer("b", device(1), Direction::Incoming, 1, TransferState::Requested),
            transfer("c", device(1), Direction::Outgoing, 1, TransferState::Cancelled),
            transfer("d", device(1), Direction::Outgoing, 1, TransferState::Done { saved: vec![] }),
        ];
        assert!(live_transfers(&transfers, name).is_empty());
    }

    #[test]
    fn a_transfer_counts_at_least_one_file() {
        let transfers = [transfer("a", device(1), Direction::Outgoing, 0, TransferState::Running)];
        assert_eq!(
            live_transfers(&transfers, name),
            vec![Live::Sending { device: "Pixel 9".into(), files: 1 }]
        );
    }

    #[test]
    fn mirrors_are_one_per_phone_and_recording_wins() {
        let windows = [(device(1), false), (device(1), true), (device(2), false)];
        assert_eq!(
            live_mirrors(windows, name),
            vec![Live::Recording { device: "Pixel 9".into() }, Live::Mirroring { device: "Galaxy".into() }]
        );
    }

    #[test]
    fn sound_each_way_is_live_on_its_own() {
        let phone = Some(device(1));
        assert!(live_sound(None, None, None, name).is_empty());
        assert_eq!(live_sound(phone, None, None, name), [Live::PhoneMic { device: "Pixel 9".into() }]);
        assert_eq!(live_sound(None, phone, None, name), [Live::PhoneSound { device: "Pixel 9".into() }]);
        assert_eq!(live_sound(None, None, phone, name), [Live::PcSound { device: "Pixel 9".into() }]);
    }

    #[test]
    fn this_pcs_sound_counts_only_while_a_phone_is_there_to_play_it() {
        let devices = |first, second| [(device(1), first), (device(2), second)];
        assert_eq!(pc_sound_phone(false, Some(device(1)), devices(true, true)), None);
        assert_eq!(pc_sound_phone(true, Some(device(2)), devices(true, true)), Some(device(2)));
        assert_eq!(pc_sound_phone(true, Some(device(2)), devices(true, false)), Some(device(1)));
        assert_eq!(pc_sound_phone(true, None, devices(false, true)), Some(device(2)));
        assert_eq!(pc_sound_phone(true, Some(device(1)), devices(false, false)), None);
    }

    #[test]
    fn serializes_for_qml() {
        let json = serde_json::to_string(&[
            Live::Sending { device: "Pixel 9".into(), files: 2 },
            Live::CallAudio,
            Live::SharingScreen { device: "Pixel 9".into() },
            Live::Gamepad { device: "Pixel 9".into() },
            Live::AdbCommand { device: "Pixel 9".into() },
            Live::Update,
        ])
        .unwrap();
        assert_eq!(
            json,
            r#"[{"kind":"sending","device":"Pixel 9","files":2},{"kind":"callAudio"},{"kind":"sharingScreen","device":"Pixel 9"},{"kind":"gamepad","device":"Pixel 9"},{"kind":"adbCommand","device":"Pixel 9"},{"kind":"update"}]"#
        );
    }
}
