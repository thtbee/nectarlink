// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Speaker volume, mute, output device enumeration, and microphone mute state
//! via Windows Core Audio (`IMMDeviceEnumerator` + `IAudioEndpointVolume`),
//! and notifications when any of them change.

#![allow(unsafe_code)]

use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::Sender,
    },
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        Media::Audio::{
            AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, DEVICE_STATE_ACTIVE, EDataFlow, ERole,
            Endpoints::{
                IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
            },
            IMMDevice, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl,
            MMDeviceEnumerator, eCapture, eCommunications, eConsole, eRender,
        },
        System::Com::{
            CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
            CoUninitialize, STGM_READ,
        },
    },
    core::{GUID, PCWSTR, PWSTR},
};

/// `PKEY_Device_FriendlyName` (`{a45c254e-df1c-4efd-8020-67d146a850e0}, 14`).
const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };

pub(crate) struct ComGuard(bool);

impl ComGuard {
    pub(crate) fn new() -> Self {
        // SAFETY: Initializes COM on the current thread if not already initialized.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self(hr.is_ok())
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Matches a successful `CoInitializeEx` on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// The console default output's endpoint ID, or `None` when there's none.
pub fn default_output_id() -> Option<String> {
    let _com = ComGuard::new();
    // SAFETY: plain enumerator calls on this thread's apartment.
    let device = unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?
    };
    device_id_string(&device)
}

/// The volume control of the device with this endpoint ID. An error while
/// it's unplugged or turned off: Windows still knows it, but it can't be set.
fn volume_of(id: &str) -> windows::core::Result<IAudioEndpointVolume> {
    // SAFETY: standard Core Audio activation on an endpoint looked up by its ID.
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDevice(&windows::core::HSTRING::from(id))?;
        device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
    }
}

/// The `(volume_percent, muted)` of the output with this endpoint ID, or
/// `None` while it isn't there.
pub fn output_state(id: &str) -> Option<(u8, bool)> {
    let _com = ComGuard::new();
    let ep = volume_of(id).ok()?;
    // SAFETY: `ep` is a valid activated `IAudioEndpointVolume`.
    unsafe {
        let scalar = ep.GetMasterVolumeLevelScalar().ok()?;
        Some(((scalar * 100.0).round().clamp(0.0, 100.0) as u8, ep.GetMute().ok()?.as_bool()))
    }
}

/// Sets the volume (`0..=100`) of the output with this endpoint ID.
pub fn set_output_volume(id: &str, level: u8) -> Result<(), String> {
    let _com = ComGuard::new();
    let ep = volume_of(id).map_err(|e| format!("that output isn't there: {e}"))?;
    let scalar = f32::from(level.min(100)) / 100.0;
    // SAFETY: `ep` is a valid activated `IAudioEndpointVolume`.
    unsafe { ep.SetMasterVolumeLevelScalar(scalar, std::ptr::null()).map_err(|e| e.to_string()) }
}

/// Mutes or unmutes the output with this endpoint ID.
pub fn set_output_mute(id: &str, muted: bool) -> Result<(), String> {
    let _com = ComGuard::new();
    let ep = volume_of(id).map_err(|e| format!("that output isn't there: {e}"))?;
    // SAFETY: `ep` is a valid activated `IAudioEndpointVolume`.
    unsafe { ep.SetMute(muted, std::ptr::null()).map_err(|e| e.to_string()) }
}

fn endpoint_volume(flow: EDataFlow) -> windows::core::Result<IAudioEndpointVolume> {
    // SAFETY: Standard Core Audio COM activation on the default console endpoint.
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(flow, eConsole)?;
        device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
    }
}

/// Reads the default speaker endpoint's `(volume_percent, muted)`.
pub fn speaker_state() -> Option<(u8, bool)> {
    let _com = ComGuard::new();
    let ep = endpoint_volume(eRender).ok()?;
    // SAFETY: `ep` is a valid activated `IAudioEndpointVolume`.
    unsafe {
        let scalar = ep.GetMasterVolumeLevelScalar().ok()?;
        let muted = ep.GetMute().ok()?.as_bool();
        let pct = (scalar * 100.0).round().clamp(0.0, 100.0) as u8;
        Some((pct, muted))
    }
}

/// Sets the default speaker endpoint's master volume (`0..=100`).
pub fn set_speaker_volume(level: u8) -> Result<(), String> {
    let _com = ComGuard::new();
    let ep = endpoint_volume(eRender).map_err(|e| format!("no speaker device: {e}"))?;
    let scalar = (f32::from(level.min(100)) / 100.0).clamp(0.0, 1.0);
    // SAFETY: `ep` is a valid activated `IAudioEndpointVolume`.
    unsafe { ep.SetMasterVolumeLevelScalar(scalar, std::ptr::null()).map_err(|e| e.to_string()) }
}

/// Sets the default speaker endpoint's mute state.
pub fn set_speaker_mute(muted: bool) -> Result<(), String> {
    let _com = ComGuard::new();
    let ep = endpoint_volume(eRender).map_err(|e| format!("no speaker device: {e}"))?;
    // SAFETY: `ep` is a valid activated `IAudioEndpointVolume`.
    unsafe { ep.SetMute(muted, std::ptr::null()).map_err(|e| e.to_string()) }
}

/// Steps the default speaker volume up by one increment (2%) and unmutes if muted.
pub fn speaker_volume_up() -> Result<(u8, bool), String> {
    let _com = ComGuard::new();
    let ep = endpoint_volume(eRender).map_err(|e| format!("no speaker device: {e}"))?;
    // SAFETY: `ep` is a valid activated `IAudioEndpointVolume`.
    unsafe {
        ep.VolumeStepUp(std::ptr::null()).map_err(|e| e.to_string())?;
        if ep.GetMute().map(|b| b.as_bool()).unwrap_or(false) {
            let _ = ep.SetMute(false, std::ptr::null());
        }
        let scalar = ep.GetMasterVolumeLevelScalar().unwrap_or(0.0);
        let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
        Ok(((scalar * 100.0).round().clamp(0.0, 100.0) as u8, muted))
    }
}

/// Steps the default speaker volume down by one increment (2%).
pub fn speaker_volume_down() -> Result<(u8, bool), String> {
    let _com = ComGuard::new();
    let ep = endpoint_volume(eRender).map_err(|e| format!("no speaker device: {e}"))?;
    // SAFETY: `ep` is a valid activated `IAudioEndpointVolume`.
    unsafe {
        ep.VolumeStepDown(std::ptr::null()).map_err(|e| e.to_string())?;
        let scalar = ep.GetMasterVolumeLevelScalar().unwrap_or(0.0);
        let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
        Ok(((scalar * 100.0).round().clamp(0.0, 100.0) as u8, muted))
    }
}

/// Toggles mute on the default speaker endpoint and returns the new muted state.
pub fn toggle_speaker_mute() -> Result<bool, String> {
    let _com = ComGuard::new();
    let ep = endpoint_volume(eRender).map_err(|e| format!("no speaker device: {e}"))?;
    // SAFETY: `ep` is a valid activated `IAudioEndpointVolume`.
    unsafe {
        let cur = ep.GetMute().map_err(|e| e.to_string())?.as_bool();
        let next = !cur;
        ep.SetMute(next, std::ptr::null()).map_err(|e| e.to_string())?;
        Ok(next)
    }
}

/// Reads whether the default capture (microphone) endpoint is muted, or `None`
/// if this PC has no default capture endpoint.
pub fn mic_muted() -> Option<bool> {
    let _com = ComGuard::new();
    let ep = endpoint_volume(eCapture).ok()?;
    // SAFETY: `ep` is a valid activated `IAudioEndpointVolume`.
    unsafe { Some(ep.GetMute().ok()?.as_bool()) }
}

/// Toggles mute on the default capture (microphone) endpoint and returns the
/// new muted state.
pub fn toggle_mic_mute() -> Result<bool, String> {
    let _com = ComGuard::new();
    let ep = endpoint_volume(eCapture).map_err(|e| format!("no microphone found: {e}"))?;
    // SAFETY: `ep` is a valid activated `IAudioEndpointVolume`.
    unsafe {
        let cur = ep.GetMute().map_err(|e| e.to_string())?.as_bool();
        let next = !cur;
        ep.SetMute(next, std::ptr::null()).map_err(|e| e.to_string())?;
        Ok(next)
    }
}

pub(super) fn device_id_string(device: &IMMDevice) -> Option<String> {
    // SAFETY: `GetId` returns a task-allocated wide string freed with `CoTaskMemFree`.
    unsafe {
        let raw: PWSTR = device.GetId().ok()?;
        if raw.is_null() {
            return None;
        }
        let s = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const _));
        s.filter(|id| !id.is_empty())
    }
}

fn device_friendly_name(device: &IMMDevice) -> Option<String> {
    // SAFETY: Reads `PKEY_Device_FriendlyName` from the read-only property store.
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let prop = store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME).ok()?;
        let s = prop.to_string();
        let trimmed = s.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }
}

/// Lists active audio render (output) endpoints on this PC, marking the current
/// default console output (`is_default: true`) and sorting the default first.
pub fn output_devices() -> Vec<nectarlink_core::AudioOutputDevice> {
    endpoints(eRender, eConsole, "Speakers")
}

/// The name of the output Windows uses for calls, or `None` when there's none.
pub fn call_output_name() -> Option<String> {
    let _com = ComGuard::new();
    // SAFETY: plain enumerator calls on this thread's apartment.
    let device = unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        enumerator.GetDefaultAudioEndpoint(eRender, eCommunications).ok()?
    };
    device_friendly_name(&device)
}

/// This PC's active outputs, each with its own volume and mute, for a phone
/// (#1731). Windows leaves out the ones that are unplugged or turned off.
pub fn outputs() -> Vec<nectarlink_core::PcOutput> {
    let _com = ComGuard::new();
    output_devices()
        .into_iter()
        .map(|device| {
            let state = output_state(&device.id);
            nectarlink_core::PcOutput {
                id: device.id,
                name: device.name,
                is_default: device.is_default,
                volume: state.map(|(volume, _)| volume),
                muted: state.map(|(_, muted)| muted),
            }
        })
        .collect()
}

/// Lists active microphones on this PC, the default communications one
/// (what calls record when none is chosen) first and marked `is_default`.
pub fn input_devices() -> Vec<nectarlink_core::AudioOutputDevice> {
    endpoints(eCapture, eCommunications, "Microphone")
}

fn endpoints(flow: EDataFlow, role: ERole, unnamed: &str) -> Vec<nectarlink_core::AudioOutputDevice> {
    let _com = ComGuard::new();
    // SAFETY: Enumerates active endpoints via `IMMDeviceEnumerator`.
    unsafe {
        let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return Vec::new();
        };
        let default_id =
            enumerator.GetDefaultAudioEndpoint(flow, role).ok().and_then(|d| device_id_string(&d));
        let Ok(collection) = enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else {
            return Vec::new();
        };
        let count = collection.GetCount().unwrap_or(0);
        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count {
            let Ok(dev) = collection.Item(i) else { continue };
            let Some(id) = device_id_string(&dev) else { continue };
            let name = device_friendly_name(&dev).unwrap_or_else(|| unnamed.into());
            let is_default = default_id.as_deref() == Some(id.as_str());
            out.push(nectarlink_core::AudioOutputDevice { id, name, is_default });
        }
        out.sort_by(|a, b| b.is_default.cmp(&a.is_default).then_with(|| a.name.cmp(&b.name)));
        out
    }
}

/// `CPolicyConfigClient` and `IPolicyConfig`: what Windows' own sound settings use
/// to change the default device. There's no public API for it; this interface
/// has stayed the same since Windows 7, and audio switchers like EarTrumpet use it.
pub(super) const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
pub(super) const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
/// `IPolicyConfig::SetDefaultEndpoint`'s place in its vtable: after `IUnknown`'s
/// three methods and ten of its own.
const SET_DEFAULT_ENDPOINT_SLOT: usize = 13;
const RELEASE_SLOT: usize = 2;

/// Makes `id`, an active output device, the default output for apps and system
/// sounds (console and multimedia), as choosing it in Windows' sound settings does.
pub fn set_default_output_device(id: &str) -> Result<(), String> {
    set_default_roles(id, &[eConsole, windows::Win32::Media::Audio::eMultimedia])
}

pub(super) fn set_default_roles(id: &str, roles: &[ERole]) -> Result<(), String> {
    use windows::core::{HRESULT, HSTRING, IUnknown, Interface};
    type SetDefaultEndpoint = unsafe extern "system" fn(*mut std::ffi::c_void, PCWSTR, ERole) -> HRESULT;
    type Release = unsafe extern "system" fn(*mut std::ffi::c_void) -> u32;
    if id.trim().is_empty() || id.chars().any(char::is_control) {
        return Err("output device id is invalid".into());
    }
    let _com = ComGuard::new();
    let wide = HSTRING::from(id);
    // SAFETY: `CPolicyConfigClient` is activated and queried for `IPolicyConfig`;
    // its vtable is read only at the documented slots, the interface pointer is
    // released once, and `wide` outlives the calls.
    unsafe {
        let unknown: IUnknown =
            CoCreateInstance(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
        let mut policy = std::ptr::null_mut();
        unknown.query(&IID_POLICY_CONFIG, &mut policy).ok().map_err(|e| e.to_string())?;
        let vtable = *(policy as *const *const usize);
        let set: SetDefaultEndpoint = std::mem::transmute(*vtable.add(SET_DEFAULT_ENDPOINT_SLOT));
        let release: Release = std::mem::transmute(*vtable.add(RELEASE_SLOT));
        let mut result = Ok(());
        for &role in roles {
            if let Err(e) = set(policy, PCWSTR(wide.as_ptr()), role).ok() {
                result = Err(e.to_string());
            }
        }
        release(policy);
        result
    }
}

/// Counts what Windows says about this PC's sound devices: one plugged in or
/// out, turned on or off, or another default. Whatever plays or records
/// compares it with the count it started at, and only looks at the devices
/// again when it moved.
static DEVICE_CHANGES: AtomicU64 = AtomicU64::new(0);

/// How often the sound devices or the default ones changed so far (since
/// [`watch`] started).
pub(crate) fn device_changes() -> u64 {
    DEVICE_CHANGES.load(Ordering::Acquire)
}

/// The most a burst of changes is waited out for: a slider that's dragged for
/// long still shows where it is.
const SETTLE_MOST: Duration = Duration::from_millis(500);

/// Whether the volume of every output is followed, not just the default one's.
static EVERY_OUTPUT: AtomicBool = AtomicBool::new(false);

/// Where [`watch`]'s thread takes its notices.
static WATCH: Mutex<Option<Sender<Notice>>> = Mutex::new(None);

/// Follows the volume and mute of every output while `on`: a phone looks at
/// them (#1731).
pub fn watch_outputs(on: bool) {
    EVERY_OUTPUT.store(on, Ordering::Release);
    if let Some(watch) = WATCH.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = watch.send(Notice::Outputs);
    }
}

/// Calls `changed` (on a worker thread, a moment after a burst of changes)
/// whenever Windows reports a change to the default speaker's or
/// microphone's volume or mute, or to the output devices (one plugged in or
/// out, a new default); and to any output's volume while [`watch_outputs`]
/// asks for it. This replaces polling: nothing runs while nothing changes.
pub fn watch(changed: fn()) {
    std::thread::Builder::new().name("audio-watch".into()).spawn(move || watch_thread(changed)).ok();
}

#[windows::core::implement(IMMNotificationClient)]
struct DeviceEvents(std::sync::mpsc::Sender<Notice>);

impl DeviceEvents {
    /// Counted before anything is told, so whoever is told sees the new count.
    fn changed(&self) {
        DEVICE_CHANGES.fetch_add(1, Ordering::AcqRel);
        let _ = self.0.send(Notice::Devices);
    }
}

#[windows::core::implement(IAudioEndpointVolumeCallback)]
struct VolumeEvents(std::sync::mpsc::Sender<Notice>);

enum Notice {
    /// A volume or mute changed.
    Volume,
    /// Devices changed; the default ones may be different now.
    Devices,
    /// Other volumes are to be followed now ([`watch_outputs`]).
    Outputs,
}

impl IMMNotificationClient_Impl for DeviceEvents_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        self.changed();
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        self.changed();
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        self.changed();
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, role: ERole, _: &PCWSTR) -> windows::core::Result<()> {
        // The communications one too: calls record from it.
        if role == eConsole || role == eCommunications {
            self.changed();
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        // Very chatty and rarely relevant (a renamed device shows on the
        // next other change).
        Ok(())
    }
}

impl IAudioEndpointVolumeCallback_Impl for VolumeEvents_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        let _ = self.0.send(Notice::Volume);
        Ok(())
    }
}

fn watch_thread(changed: fn()) {
    let _com = ComGuard::new();
    let (tx, rx) = std::sync::mpsc::channel();
    // SAFETY: Core Audio COM calls on this MTA thread; the callbacks only
    // send on a channel, and are unregistered before they're dropped.
    unsafe {
        let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return;
        };
        let devices: IMMNotificationClient = DeviceEvents(tx.clone()).into();
        if enumerator.RegisterEndpointNotificationCallback(&devices).is_err() {
            return;
        }
        *WATCH.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx.clone());
        let volume: IAudioEndpointVolumeCallback = VolumeEvents(tx).into();
        // The default speaker and microphone being watched, and the other
        // outputs while a phone looks at them.
        let mut watched: Vec<IAudioEndpointVolume> = Vec::new();
        let rewatch = |watched: &mut Vec<IAudioEndpointVolume>| {
            for ep in watched.drain(..) {
                let _ = ep.UnregisterControlChangeNotify(&volume);
            }
            for flow in [eRender, eCapture] {
                if let Ok(ep) = endpoint_volume(flow)
                    && ep.RegisterControlChangeNotify(&volume).is_ok()
                {
                    watched.push(ep);
                }
            }
            if !EVERY_OUTPUT.load(Ordering::Acquire) {
                return;
            }
            for output in output_devices().into_iter().filter(|output| !output.is_default) {
                if let Ok(ep) = volume_of(&output.id)
                    && ep.RegisterControlChangeNotify(&volume).is_ok()
                {
                    watched.push(ep);
                }
            }
        };
        rewatch(&mut watched);
        while let Ok(first) = rx.recv() {
            if matches!(first, Notice::Outputs) {
                rewatch(&mut watched);
                // Whatever changed just before they were followed.
                if EVERY_OUTPUT.load(Ordering::Acquire) {
                    changed();
                }
                continue;
            }
            // Settle: a slider drag or a device switch sends many at once.
            let mut devices_changed = matches!(first, Notice::Devices);
            let since = Instant::now();
            while let Some(left) = SETTLE_MOST.checked_sub(since.elapsed())
                && let Ok(next) = rx.recv_timeout(left.min(Duration::from_millis(150)))
            {
                devices_changed |= !matches!(next, Notice::Volume);
            }
            if devices_changed {
                rewatch(&mut watched);
            }
            changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_speaker_mic_and_output_devices_without_mutating() {
        if let Some((vol, _muted)) = speaker_state() {
            assert!(vol <= 100);
        }
        let _ = mic_muted();
        let devices = output_devices();
        if let Some(id) = default_output_id() {
            assert!(output_state(&id).is_none_or(|(level, _)| level <= 100));
        }
        assert_eq!(output_state("{0.0.0.00000000}.{not-a-device}"), None);
        let outputs = outputs();
        assert_eq!(outputs.len(), devices.len());
        assert!(outputs.iter().all(|o| o.volume.is_none_or(|level| level <= 100)));
        assert!(devices.iter().filter(|d| d.is_default).count() <= 1);
        for d in &devices {
            assert!(!d.id.is_empty());
            assert!(!d.name.is_empty());
        }
    }

    /// Calls Windows for real, so not on CI: making the current default output the
    /// default again changes nothing the user hears, and a made-up device fails.
    #[test]
    #[ignore = "uses this PC's audio devices"]
    fn the_default_output_can_be_set() {
        let before = output_devices();
        let Some(default) = before.iter().find(|d| d.is_default) else { return };
        set_default_output_device(&default.id).expect("setting the current default output");
        let after = output_devices();
        assert_eq!(after.iter().find(|d| d.is_default).map(|d| &d.id), Some(&default.id));
        assert!(set_default_output_device("{0.0.0.00000000}.{not-a-device}").is_err());
        assert!(set_default_output_device("").is_err());
    }
}
