// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What set-up keeps in a file until it's done, and what it needs to take the
//! cable away again: the default devices from before, as Windows can switch to
//! the cable when it first shows up, often only after the restart, and the PC
//! goes silent then; the output from before; and that NectarLink installed it.

use std::{
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use windows::Win32::Media::Audio::{EDataFlow, ERole, eCapture, eRender};

use super::{ROUTE, audio, default_id, detect, endpoints, rename};
use crate::core_host;

/// How long the default devices are looked after once the cable is there.
const SETTLE: u32 = 20;
const BETWEEN_LOOKS: Duration = Duration::from_millis(500);
/// How long a set-up that never brought a cable is waited for.
const GIVE_UP_AFTER: u64 = 24 * 60 * 60;

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Kept {
    /// NectarLink installed the cable, so it offers to remove it.
    pub installed: bool,
    /// The output that was chosen before the cable; `None` for none.
    pub output_before: Option<String>,
    /// The default devices from before, until the cable has shown up.
    pub defaults: Vec<DefaultDevice>,
    /// The cable still needs its new name.
    pub rename: bool,
    /// When set-up started, in seconds since 1970.
    pub since: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct DefaultDevice {
    /// Windows' numbers for speakers or microphones, and for what it's the default.
    pub flow: i32,
    pub role: i32,
    pub id: String,
}

impl Kept {
    /// Whether something is left to do once the cable shows up.
    pub(super) fn is_waiting(&self) -> bool {
        self.rename || !self.defaults.is_empty()
    }
}

/// One change at a time.
fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn file() -> Option<std::path::PathBuf> {
    Some(core_host::try_data_dir()?.join("vb-cable.json"))
}

pub(super) fn load() -> Kept {
    file().map(|file| nectarlink_core::state_file::read_once(&file).or_default()).unwrap_or_default()
}

pub(super) fn update(change: impl FnOnce(&mut Kept)) {
    let Some(file) = file() else { return };
    let _one = lock();
    let before: Kept = match nectarlink_core::state_file::read(&file) {
        // Written over, what it has would be lost.
        nectarlink_core::state_file::Kept::Unreadable(error) => {
            tracing::warn!(%error, "can't read what the microphone's set-up kept");
            return;
        }
        read => read.or_default(),
    };
    let mut kept = before.clone();
    change(&mut kept);
    if kept != before
        && let Err(error) = nectarlink_core::state_file::write_json(&file, &kept)
    {
        tracing::warn!(%error, "can't keep what the microphone's set-up needs later");
    }
}

pub(super) fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Whether set-up waits for the cable to show up, as it may until a restart.
fn is_waiting() -> bool {
    load().is_waiting()
}

/// The cable is about to be chosen: where to go back to when it's removed.
pub fn remember_output(before: Option<String>) {
    if before.as_deref() != Some(ROUTE) {
        update(|kept| kept.output_before = before);
    }
}

/// The cable isn't on this PC any more: nothing of it is kept, and the
/// microphone plays where it did before.
pub fn cable_was_removed() {
    if file().is_none() {
        return;
    }
    let kept = load();
    let chosen = crate::phone_mic::chosen_output().as_deref() == Some(ROUTE);
    // A set-up that runs has written its part and has no cable yet.
    if !kept.installed && !chosen {
        return;
    }
    update(|kept| *kept = Kept::default());
    crate::phone_mic::leave_cable(kept.output_before);
}

/// Whether a thread looks out for the cable.
static WATCHING: Mutex<bool> = Mutex::new(false);

/// Does what's left of set-up once the cable shows up. Also at each start of
/// the app, as that can take a restart of Windows.
pub fn finish_later() {
    let mut watching = WATCHING.lock().unwrap_or_else(|e| e.into_inner());
    if *watching || !is_waiting() {
        return;
    }
    *watching = nectarlink_core::threads::spawn("mic-setup-finish", || {
        while !finished() {
            look_for_cable();
        }
    })
    .is_some();
}

/// Nothing is left to do. Asked under the lock [`finish_later`] takes, so what
/// it's called for is never missed.
fn finished() -> bool {
    let mut watching = WATCHING.lock().unwrap_or_else(|e| e.into_inner());
    *watching = is_waiting();
    !*watching
}

/// Looks once, and then waits until Windows' sound devices changed (or a minute).
fn look_for_cable() {
    let changes = audio::device_changes();
    let cable = detect();
    if cable.ready() {
        let kept = load();
        if kept.rename
            && cable.name == super::ORIGINAL
            && let Err(e) = rename(&cable, false)
        {
            tracing::warn!(%e, "VB-CABLE is ready with its original name");
        }
        settle(&kept.defaults);
        update(|kept| {
            kept.defaults.clear();
            kept.rename = false;
        });
        core_host::host().hub.changed(crate::state::Changes::MIC);
        return;
    }
    if cable.is_gone() && now().saturating_sub(load().since) > GIVE_UP_AFTER {
        update(|kept| *kept = Kept::default());
        return;
    }
    let began = Instant::now();
    while audio::device_changes() == changes && began.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// The default devices as they are now.
pub(super) fn defaults() -> Vec<DefaultDevice> {
    use windows::Win32::Media::Audio::{eCommunications, eConsole, eMultimedia};
    let mut found = Vec::new();
    for flow in [eRender, eCapture] {
        for role in [eConsole, eMultimedia, eCommunications] {
            if let Some(id) = default_id(flow, role) {
                found.push(DefaultDevice { flow: flow.0, role: role.0, id });
            }
        }
    }
    found
}

/// Undoes Windows' switch to the cable, for a few seconds: it can come a moment
/// after the cable does. Another device stands in only at the end, as a headset
/// can take that long after a restart.
fn settle(before: &[DefaultDevice]) {
    for look in 1..=SETTLE {
        std::thread::sleep(BETWEEN_LOOKS);
        restore(before, look == SETTLE);
    }
}

fn restore(before: &[DefaultDevice], any: bool) {
    for device in before {
        let (flow, role) = (EDataFlow(device.flow), ERole(device.role));
        let Some(now) = default_id(flow, role) else { continue };
        let Ok(there) = endpoints(flow) else { continue };
        if let Some(id) = go_back_to(&now, &device.id, &there, any)
            && let Err(e) = audio::set_default_roles(id, &[role])
        {
            tracing::warn!(%e, "could not restore a default after cable setup");
        }
    }
}

/// The device to make the default again in place of `now`: the one from
/// `before`, or with `any` another one if that's not there. `None` when the
/// cable isn't the default: what the user chose stays. `there`: the devices
/// that are plugged in, and whether each is the cable.
fn go_back_to<'a>(now: &str, before: &str, there: &'a [(String, bool)], any: bool) -> Option<&'a str> {
    if !there.iter().any(|(id, cable)| *cable && id == now) {
        return None;
    }
    let mut others = there.iter().filter(|(_, cable)| !cable).map(|(id, _)| id.as_str());
    others.clone().find(|id| *id == before).or_else(|| if any { others.next() } else { None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_switch_to_the_cable_is_undone() {
        let there = [("cable".to_owned(), true), ("hdmi".to_owned(), false), ("speakers".to_owned(), false)];
        assert_eq!(go_back_to("cable", "speakers", &there, false), Some("speakers"));
        assert_eq!(go_back_to("cable", "speakers", &there, true), Some("speakers"));
        // Chosen since.
        assert_eq!(go_back_to("hdmi", "speakers", &there, true), None);
        // The headset from before isn't there: waited for first, then another one.
        assert_eq!(go_back_to("cable", "headset", &there, false), None);
        assert_eq!(go_back_to("cable", "headset", &there, true), Some("hdmi"));
        // Nothing but the cable: it stays.
        assert_eq!(go_back_to("cable", "speakers", &there[..1], true), None);
    }

    #[test]
    fn what_is_kept_is_read_back_and_waits_until_the_cable_was_there() {
        let mut kept = Kept {
            installed: true,
            output_before: Some("speakers".into()),
            defaults: vec![DefaultDevice { flow: eRender.0, role: 0, id: "speakers".into() }],
            rename: false,
            since: 1,
        };
        let json = serde_json::to_vec(&kept).unwrap();
        assert_eq!(serde_json::from_slice::<Kept>(&json).unwrap(), kept);
        assert!(kept.is_waiting());
        kept.defaults.clear();
        assert!(!kept.is_waiting());
        kept.rename = true;
        assert!(kept.is_waiting());
        // One from another version, with less in it.
        assert_eq!(serde_json::from_str::<Kept>("{}").unwrap(), Kept::default());
    }
}
