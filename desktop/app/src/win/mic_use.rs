// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Whether an app records from the other end of a virtual audio cable
//! (`crate::phone_mic::auto_start`), from Core Audio's sessions. Nothing is
//! recorded to find out.

#![allow(unsafe_code)]

use std::time::Duration;

use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        Media::Audio::{
            AudioSessionStateActive, DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2,
            IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture,
        },
        System::Com::{CLSCTX_ALL, CoCreateInstance, STGM_READ},
    },
    core::{GUID, HSTRING, Interface},
};

use super::audio::{ComGuard, device_changes};

/// `PKEY_DeviceInterface_FriendlyName`: the sound card or cable an endpoint
/// belongs to ("VB-Audio Virtual Cable"), whatever the endpoint is called.
const PKEY_ADAPTER_NAME: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0x026e516e_b814_414b_83cd_856d6fef4822), pid: 2 };

/// How often to look. Asking an open session manager takes well under a
/// millisecond, and it's only done with the switch on.
pub const LOOK_EVERY: Option<Duration> = Some(Duration::from_secs(1));

pub struct MicUse {
    /// The microphones that carry what's played into `output`.
    managers: Vec<IAudioSessionManager2>,
    output: String,
    changes: u64,
    /// Last: the managers go before COM does.
    _com: ComGuard,
}

impl MicUse {
    /// `_changed` is for systems that say so themselves when something records.
    pub fn new(_changed: impl Fn() + Send + 'static) -> Self {
        Self { managers: Vec::new(), output: String::new(), changes: device_changes(), _com: ComGuard::new() }
    }

    /// Whether the sound devices changed since the last look.
    pub fn devices_changed(&mut self) -> bool {
        let now = device_changes();
        let changed = std::mem::replace(&mut self.changes, now) != now;
        if changed {
            self.output.clear();
        }
        changed
    }

    /// Whether an app other than this one records what's played into `output`
    /// (an endpoint ID).
    pub fn in_use(&mut self, output: &str) -> bool {
        if self.output != output {
            self.managers = other_ends(output).unwrap_or_default();
            output.clone_into(&mut self.output);
        }
        let own = std::process::id();
        self.managers.iter().any(|manager| recorded(manager, own).unwrap_or(false))
    }
}

/// The microphones of the cable that `output` is the playback end of.
fn other_ends(output: &str) -> windows::core::Result<Vec<IAudioSessionManager2>> {
    // SAFETY: plain Core Audio calls in this thread's apartment.
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let Some(cable) = adapter_name(&enumerator.GetDevice(&HSTRING::from(output))?) else {
            return Ok(Vec::new());
        };
        let microphones = enumerator.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        Ok((0..microphones.GetCount()?)
            .filter_map(|i| microphones.Item(i).ok())
            .filter(|device| adapter_name(device).as_deref() == Some(cable.as_str()))
            .filter_map(|device| device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).ok())
            .collect())
    }
}

fn adapter_name(device: &IMMDevice) -> Option<String> {
    // SAFETY: reads one property of the device's read-only store.
    let name = unsafe { device.OpenPropertyStore(STGM_READ).ok()?.GetValue(&PKEY_ADAPTER_NAME).ok()? };
    let name = name.to_string();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

fn recorded(manager: &IAudioSessionManager2, own: u32) -> windows::core::Result<bool> {
    // SAFETY: reads the sessions of a device that `manager` was opened for.
    unsafe {
        let sessions = manager.GetSessionEnumerator()?;
        Ok((0..sessions.GetCount()?).any(|i| {
            // One that ended meanwhile says nothing about the others.
            let Ok(session) = sessions.GetSession(i) else { return false };
            let active = session.GetState().is_ok_and(|state| state == AudioSessionStateActive);
            active
                && session.cast::<IAudioSessionControl2>().is_ok_and(|s| s.GetProcessId().unwrap_or(0) != own)
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_output_that_isnt_there_is_never_in_use() {
        let mut uses = MicUse::new(|| {});
        assert!(!uses.in_use("{0.0.0.00000000}.{not-a-device}"));
        assert!(uses.managers.is_empty());
    }

    #[test]
    fn a_change_to_the_devices_looks_for_the_cable_again() {
        let mut uses = MicUse::new(|| {});
        uses.output = "cable".into();
        uses.changes = uses.changes.wrapping_sub(1);
        assert!(uses.devices_changed());
        assert!(uses.output.is_empty());
    }
}
