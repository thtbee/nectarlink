// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! macOS speaker volume, mute, and state via CoreAudio (`AudioToolbox`
//! virtual main volume for sub-millisecond updates, with `osascript` fallback).

#![allow(unsafe_code)]

use std::{
    ffi::c_void,
    mem::size_of,
    ptr,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

type OSStatus = i32;
pub(super) type AudioObjectID = u32;

const K_AUDIO_OBJECT_SYSTEM_OBJECT: AudioObjectID = 1;
const K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN: u32 = 0;

const K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL: u32 = u32::from_be_bytes(*b"glob");
const K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT: u32 = u32::from_be_bytes(*b"outp");
const K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE: u32 = u32::from_be_bytes(*b"dOut");
const K_AUDIO_DEVICE_PROPERTY_MUTE: u32 = u32::from_be_bytes(*b"mute");
const K_AUDIO_HARDWARE_SERVICE_VIRTUAL_MAIN_VOLUME: u32 = u32::from_be_bytes(*b"vmvc");

#[repr(C)]
#[derive(Clone, Copy)]
struct AudioObjectPropertyAddress {
    m_selector: u32,
    m_scope: u32,
    m_element: u32,
}

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyDataSize(
        in_object_id: AudioObjectID,
        in_address: *const AudioObjectPropertyAddress,
        in_qualifier_data_size: u32,
        in_qualifier_data: *const c_void,
        out_data_size: *mut u32,
    ) -> OSStatus;
    fn AudioObjectGetPropertyData(
        in_object_id: AudioObjectID,
        in_address: *const AudioObjectPropertyAddress,
        in_qualifier_data_size: u32,
        in_qualifier_data: *const c_void,
        io_data_size: *mut u32,
        out_data: *mut c_void,
    ) -> OSStatus;
    fn AudioObjectSetPropertyData(
        in_object_id: AudioObjectID,
        in_address: *const AudioObjectPropertyAddress,
        in_qualifier_data_size: u32,
        in_qualifier_data: *const c_void,
        in_data_size: u32,
        in_data: *const c_void,
    ) -> OSStatus;
    fn AudioObjectAddPropertyListener(
        in_object_id: AudioObjectID,
        in_address: *const AudioObjectPropertyAddress,
        in_listener: PropertyListener,
        in_client_data: *mut c_void,
    ) -> OSStatus;
    fn AudioObjectRemovePropertyListener(
        in_object_id: AudioObjectID,
        in_address: *const AudioObjectPropertyAddress,
        in_listener: PropertyListener,
        in_client_data: *mut c_void,
    ) -> OSStatus;
}

/// `AudioObjectPropertyListenerProc`.
type PropertyListener = unsafe extern "C" fn(
    in_object_id: AudioObjectID,
    in_number_addresses: u32,
    in_addresses: *const AudioObjectPropertyAddress,
    in_client_data: *mut c_void,
) -> OSStatus;

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioHardwareServiceGetPropertyData(
        in_object_id: AudioObjectID,
        in_address: *const AudioObjectPropertyAddress,
        in_qualifier_data_size: u32,
        in_qualifier_data: *const c_void,
        io_data_size: *mut u32,
        out_data: *mut c_void,
    ) -> OSStatus;
    fn AudioHardwareServiceSetPropertyData(
        in_object_id: AudioObjectID,
        in_address: *const AudioObjectPropertyAddress,
        in_qualifier_data_size: u32,
        in_qualifier_data: *const c_void,
        in_data_size: u32,
        in_data: *const c_void,
    ) -> OSStatus;
}

fn default_output_device() -> Option<AudioObjectID> {
    default_device(K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE)
}

/// The system's default device for `selector` (input or output).
fn default_device(selector: u32) -> Option<AudioObjectID> {
    let addr = AudioObjectPropertyAddress {
        m_selector: selector,
        m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
        m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
    };
    let mut device: AudioObjectID = 0;
    let mut size = size_of::<AudioObjectID>() as u32;
    // SAFETY: stack-allocated `AudioObjectID` matching `size`.
    let status = unsafe {
        AudioObjectGetPropertyData(
            K_AUDIO_OBJECT_SYSTEM_OBJECT,
            &addr,
            0,
            ptr::null(),
            &mut size,
            (&raw mut device).cast::<c_void>(),
        )
    };
    if status == 0 && device != 0 { Some(device) } else { None }
}

/// The main volume (0 to 100) of `dev` in `scope`, or `None` when it has none.
fn main_volume(dev: AudioObjectID, scope: u32) -> Option<u8> {
    let vol_addr = AudioObjectPropertyAddress {
        m_selector: K_AUDIO_HARDWARE_SERVICE_VIRTUAL_MAIN_VOLUME,
        m_scope: scope,
        m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
    };
    let mut scalar: f32 = 0.0;
    let mut vol_size = size_of::<f32>() as u32;
    // SAFETY: stack-allocated `f32` matching `vol_size`.
    let vol_status = unsafe {
        AudioHardwareServiceGetPropertyData(
            dev,
            &vol_addr,
            0,
            ptr::null(),
            &mut vol_size,
            (&raw mut scalar).cast::<c_void>(),
        )
    };
    (vol_status == 0).then(|| (scalar.clamp(0.0, 1.0) * 100.0).round() as u8)
}

fn coreaudio_speaker_state() -> Option<(u8, bool)> {
    let dev = default_output_device()?;
    let vol = main_volume(dev, K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT)?;
    Some((vol, mute_of(dev).unwrap_or(false)))
}

/// Whether the output `dev` is muted, or `None` when it can't be.
fn mute_of(dev: AudioObjectID) -> Option<bool> {
    device_u32(dev, K_AUDIO_DEVICE_PROPERTY_MUTE, K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT)
        .map(|muted| muted != 0)
}

/// A number `dev` says about itself, or `None` when it doesn't.
fn device_u32(dev: AudioObjectID, selector: u32, scope: u32) -> Option<u32> {
    let addr = AudioObjectPropertyAddress {
        m_selector: selector,
        m_scope: scope,
        m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
    };
    let mut value: u32 = 0;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: stack-allocated `u32` matching `size`.
    let status = unsafe {
        AudioObjectGetPropertyData(dev, &addr, 0, ptr::null(), &mut size, (&raw mut value).cast::<c_void>())
    };
    (status == 0).then_some(value)
}

fn coreaudio_set_volume(level: u8) -> Result<(), String> {
    let dev = default_output_device().ok_or_else(|| "no default output device".to_string())?;
    set_volume_of(dev, level)
}

/// Sets the main volume (`0..=100`) of the output `dev`.
fn set_volume_of(dev: AudioObjectID, level: u8) -> Result<(), String> {
    let addr = AudioObjectPropertyAddress {
        m_selector: K_AUDIO_HARDWARE_SERVICE_VIRTUAL_MAIN_VOLUME,
        m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT,
        m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
    };
    let scalar: f32 = f32::from(level.min(100)) / 100.0;
    // SAFETY: `scalar` is a valid stack `f32` of size `size_of::<f32>()`.
    let status = unsafe {
        AudioHardwareServiceSetPropertyData(
            dev,
            &addr,
            0,
            ptr::null(),
            size_of::<f32>() as u32,
            (&raw const scalar).cast::<c_void>(),
        )
    };
    if status == 0 { Ok(()) } else { Err(format!("CoreAudio volume failed (OSStatus {status})")) }
}

fn coreaudio_set_mute(muted: bool) -> Result<(), String> {
    let dev = default_output_device().ok_or_else(|| "no default output device".to_string())?;
    set_mute_of(dev, muted)
}

/// Mutes or unmutes the output `dev`.
fn set_mute_of(dev: AudioObjectID, muted: bool) -> Result<(), String> {
    let addr = AudioObjectPropertyAddress {
        m_selector: K_AUDIO_DEVICE_PROPERTY_MUTE,
        m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT,
        m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
    };
    let val: u32 = u32::from(muted);
    // SAFETY: `val` is a valid stack `u32` of size `size_of::<u32>()`.
    let status = unsafe {
        AudioObjectSetPropertyData(
            dev,
            &addr,
            0,
            ptr::null(),
            size_of::<u32>() as u32,
            (&raw const val).cast::<c_void>(),
        )
    };
    if status == 0 { Ok(()) } else { Err(format!("CoreAudio mute failed (OSStatus {status})")) }
}

fn parse_speaker_state(text: &str) -> Option<(u8, bool)> {
    let mut parts = text.split_whitespace();
    let vol: u8 = parts.next()?.parse().ok()?;
    let muted: bool = parts.next()?.parse().unwrap_or(false);
    Some((vol, muted))
}

pub fn speaker_state() -> Option<(u8, bool)> {
    if let Some(state) = coreaudio_speaker_state() {
        return Some(state);
    }
    let output = std::process::Command::new("osascript")
        .args([
            "-e",
            "set v to get volume settings",
            "-e",
            "(output volume of v as string) & \" \" & (output muted of v as string)",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_speaker_state(&String::from_utf8_lossy(&output.stdout))
}

fn run_osascript(script: &str) -> Result<(), String> {
    let output =
        std::process::Command::new("osascript").args(["-e", script]).output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let msg = stderr.trim();
        return Err(if msg.is_empty() {
            format!("osascript failed with exit code {:?}", output.status.code())
        } else {
            msg.to_string()
        });
    }
    Ok(())
}

pub fn set_speaker_volume(level: u8) -> Result<(), String> {
    if coreaudio_set_volume(level).is_ok() {
        return Ok(());
    }
    run_osascript(&format!("set volume output volume {level}"))
}

pub fn set_speaker_mute(muted: bool) -> Result<(), String> {
    if coreaudio_set_mute(muted).is_ok() {
        return Ok(());
    }
    run_osascript(&format!("set volume output muted {muted}"))
}

pub fn toggle_speaker_mute() -> Result<bool, String> {
    let (_, muted) = speaker_state().unwrap_or((50, false));
    let next = !muted;
    set_speaker_mute(next)?;
    Ok(next)
}

pub fn speaker_volume_up() -> Result<(u8, bool), String> {
    let (vol, muted) = speaker_state().unwrap_or((50, false));
    let next = vol.saturating_add(5).min(100);
    set_speaker_volume(next)?;
    Ok((next, muted))
}

pub fn speaker_volume_down() -> Result<(u8, bool), String> {
    let (vol, muted) = speaker_state().unwrap_or((50, false));
    let next = vol.saturating_sub(5);
    set_speaker_volume(next)?;
    Ok((next, muted))
}

static LAST_MIC_VOL: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(75);

/// The microphone's volume (0 to 100), or `None` when there is no microphone
/// or macOS has no volume for it.
pub fn mic_volume() -> Option<u8> {
    let dev = default_device(K_AUDIO_HARDWARE_PROPERTY_DEFAULT_INPUT_DEVICE)?;
    main_volume(dev, K_AUDIO_OBJECT_PROPERTY_SCOPE_INPUT)
}

pub fn mic_muted() -> Option<bool> {
    mic_volume().map(|vol| vol == 0)
}

pub fn toggle_mic_mute() -> Result<bool, String> {
    let current_vol = mic_volume().ok_or_else(|| "Couldn't read microphone volume".to_string())?;
    let muted = current_vol == 0;
    let next = !muted;
    let vol = if next {
        if current_vol > 0 {
            LAST_MIC_VOL.store(current_vol, std::sync::atomic::Ordering::Relaxed);
        }
        0
    } else {
        let saved = LAST_MIC_VOL.load(std::sync::atomic::Ordering::Relaxed);
        if saved > 0 { saved } else { 75 }
    };
    let script = format!("set volume input volume {vol}");
    run_osascript(&script)?;
    Ok(next)
}

pub fn output_devices() -> Vec<nectarlink_core::AudioOutputDevice> {
    vec![nectarlink_core::AudioOutputDevice {
        id: "default".into(),
        name: "Default macOS Output".into(),
        is_default: true,
    }]
}

/// The devices the Mac can play on, as its Sound settings list them.
fn output_ids() -> Vec<AudioObjectID> {
    all_devices()
        .into_iter()
        .filter(|&dev| channels(dev, K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT) > 0)
        .filter(|&dev| {
            let says = |selector, scope| device_u32(dev, selector, scope);
            says(K_AUDIO_DEVICE_PROPERTY_IS_HIDDEN, K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL).unwrap_or(0) == 0
                && says(K_AUDIO_DEVICE_PROPERTY_CAN_BE_DEFAULT, K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT)
                    .unwrap_or(1)
                    != 0
        })
        .collect()
}

/// The output with CoreAudio UID `id`, while it's there.
fn output_with(id: &str) -> Result<AudioObjectID, String> {
    output_ids()
        .into_iter()
        .find(|&dev| device_string(dev, K_AUDIO_DEVICE_PROPERTY_DEVICE_UID).as_deref() == Some(id))
        .ok_or_else(|| "that output isn't there".to_owned())
}

/// The output with CoreAudio UID `id` that a call plays on, while it's there.
pub(super) fn output_for_call(id: &str) -> Option<AudioObjectID> {
    output_with(id).ok()
}

/// Whether the device is still there: false once it's unplugged or turned off.
pub(super) fn is_alive(device: AudioObjectID) -> bool {
    device_u32(device, K_AUDIO_DEVICE_PROPERTY_DEVICE_IS_ALIVE, K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL)
        .is_some_and(|alive| alive != 0)
}

/// The Mac's outputs, each with its own volume and mute, for a phone (#1731).
/// An ID is the device's CoreAudio UID, which stays the same across restarts.
/// One the Mac can't turn up or down (most HDMI displays) has no volume.
pub fn outputs() -> Vec<nectarlink_core::PcOutput> {
    let default = default_output_device();
    output_ids()
        .into_iter()
        .filter_map(|dev| {
            let id = device_string(dev, K_AUDIO_DEVICE_PROPERTY_DEVICE_UID)?;
            let name = device_string(dev, K_AUDIO_OBJECT_PROPERTY_NAME).unwrap_or_else(|| id.clone());
            Some(nectarlink_core::PcOutput {
                id,
                name,
                is_default: Some(dev) == default,
                volume: main_volume(dev, K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT),
                muted: mute_of(dev),
            })
        })
        .collect()
}

/// Sets the volume (`0..=100`) of the output `id`, and of no other.
pub fn set_output_volume(id: &str, level: u8) -> Result<(), String> {
    set_volume_of(output_with(id)?, level)
}

/// Mutes or unmutes the output `id`, and no other.
pub fn set_output_mute(id: &str, muted: bool) -> Result<(), String> {
    set_mute_of(output_with(id)?, muted)
}

/// Makes the output `id` the one the Mac plays on, as choosing it in the
/// Sound settings does.
pub fn set_default_output_device(id: &str) -> Result<(), String> {
    let dev = output_with(id)?;
    let addr = AudioObjectPropertyAddress {
        m_selector: K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE,
        m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
        m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
    };
    // SAFETY: `dev` is a stack `AudioObjectID` of the size given.
    let status = unsafe {
        AudioObjectSetPropertyData(
            K_AUDIO_OBJECT_SYSTEM_OBJECT,
            &addr,
            0,
            ptr::null(),
            size_of::<AudioObjectID>() as u32,
            (&raw const dev).cast::<c_void>(),
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(format!("CoreAudio couldn't switch the output (OSStatus {status})"))
    }
}

const K_AUDIO_DEVICE_PROPERTY_IS_HIDDEN: u32 = u32::from_be_bytes(*b"hidn");
const K_AUDIO_DEVICE_PROPERTY_CAN_BE_DEFAULT: u32 = u32::from_be_bytes(*b"dflt");
const K_AUDIO_DEVICE_PROPERTY_VOLUME_SCALAR: u32 = u32::from_be_bytes(*b"volm");
/// Any of a device's channels, for a listener.
const K_AUDIO_OBJECT_PROPERTY_ELEMENT_WILDCARD: u32 = 0xFFFF_FFFF;

const K_AUDIO_OBJECT_PROPERTY_SCOPE_INPUT: u32 = u32::from_be_bytes(*b"inpt");
const K_AUDIO_HARDWARE_PROPERTY_DEVICES: u32 = u32::from_be_bytes(*b"dev#");
const K_AUDIO_HARDWARE_PROPERTY_DEFAULT_INPUT_DEVICE: u32 = u32::from_be_bytes(*b"dIn ");
const K_AUDIO_DEVICE_PROPERTY_STREAM_CONFIGURATION: u32 = u32::from_be_bytes(*b"slay");
const K_AUDIO_DEVICE_PROPERTY_DEVICE_IS_ALIVE: u32 = u32::from_be_bytes(*b"livn");
const K_AUDIO_DEVICE_PROPERTY_DEVICE_UID: u32 = u32::from_be_bytes(*b"uid ");
const K_AUDIO_OBJECT_PROPERTY_NAME: u32 = u32::from_be_bytes(*b"lnam");
const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

type CFStringRef = *const c_void;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringGetCString(string: CFStringRef, buffer: *mut u8, buffer_size: isize, encoding: u32) -> u8;
    fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
    fn CFStringGetLength(string: CFStringRef) -> isize;
    fn CFStringCreateWithCString(
        alloc: *const c_void,
        c_str: *const std::ffi::c_char,
        encoding: u32,
    ) -> *const c_void;
    fn CFRelease(object: *const c_void);
}

/// A CoreFoundation string, released when dropped.
pub(super) struct CfString(CFStringRef);

impl CfString {
    pub(super) fn new(text: &str) -> Option<CfString> {
        let c = std::ffi::CString::new(text).ok()?;
        // SAFETY: `c` is a NUL-terminated string that outlives the call.
        let string =
            unsafe { CFStringCreateWithCString(ptr::null(), c.as_ptr().cast(), K_CF_STRING_ENCODING_UTF8) };
        (!string.is_null()).then_some(CfString(string))
    }

    /// Takes a string CoreAudio handed over (it follows the "Get" rule for
    /// properties: the caller releases it).
    fn owned(string: CFStringRef) -> Option<CfString> {
        (!string.is_null()).then_some(CfString(string))
    }

    pub(super) fn as_raw(&self) -> CFStringRef {
        self.0
    }

    fn to_text(&self) -> Option<String> {
        // SAFETY: `self.0` is a live CFString.
        let size = unsafe {
            CFStringGetMaximumSizeForEncoding(CFStringGetLength(self.0), K_CF_STRING_ENCODING_UTF8)
        } + 1;
        let mut buf = vec![0u8; usize::try_from(size).ok()?];
        // SAFETY: `buf` holds `size` bytes.
        if unsafe { CFStringGetCString(self.0, buf.as_mut_ptr(), size, K_CF_STRING_ENCODING_UTF8) } == 0 {
            return None;
        }
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        String::from_utf8(buf[..end].to_vec()).ok()
    }
}

impl Drop for CfString {
    fn drop(&mut self) {
        // SAFETY: a string this wrapper owns one reference to.
        unsafe { CFRelease(self.0) };
    }
}

fn device_string(device: AudioObjectID, selector: u32) -> Option<String> {
    let addr = AudioObjectPropertyAddress {
        m_selector: selector,
        m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
        m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
    };
    let mut string: CFStringRef = ptr::null();
    let mut size = size_of::<CFStringRef>() as u32;
    // SAFETY: a stack pointer of the size CoreAudio writes for a string property.
    let status = unsafe {
        AudioObjectGetPropertyData(
            device,
            &addr,
            0,
            ptr::null(),
            &mut size,
            (&raw mut string).cast::<c_void>(),
        )
    };
    if status != 0 {
        return None;
    }
    CfString::owned(string)?.to_text()
}

/// How many input channels `device` has (none for a speaker).
fn input_channels(device: AudioObjectID) -> u32 {
    channels(device, K_AUDIO_OBJECT_PROPERTY_SCOPE_INPUT)
}

/// How many channels `device` has in `scope` (input or output).
fn channels(device: AudioObjectID, scope: u32) -> u32 {
    let addr = AudioObjectPropertyAddress {
        m_selector: K_AUDIO_DEVICE_PROPERTY_STREAM_CONFIGURATION,
        m_scope: scope,
        m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
    };
    let mut size = 0u32;
    // SAFETY: `size` is a stack u32.
    if unsafe { AudioObjectGetPropertyDataSize(device, &addr, 0, ptr::null(), &mut size) } != 0 || size < 8 {
        return 0;
    }
    // An AudioBufferList: a count, then that many { channels, byte size, data }.
    // A u64 buffer keeps it aligned for the pointers inside.
    let mut list = vec![0u64; (size as usize).div_ceil(8)];
    // SAFETY: `list` has at least `size` bytes.
    if unsafe {
        AudioObjectGetPropertyData(device, &addr, 0, ptr::null(), &mut size, list.as_mut_ptr().cast())
    } != 0
    {
        return 0;
    }
    let bytes: &[u8] = {
        // SAFETY: viewing the same allocation as bytes.
        unsafe { std::slice::from_raw_parts(list.as_ptr().cast::<u8>(), (size as usize).min(list.len() * 8)) }
    };
    let word =
        |at: usize| bytes.get(at..at + 4).map(|b| u32::from_ne_bytes(b.try_into().unwrap_or_default()));
    let count = word(0).unwrap_or(0) as usize;
    (0..count).filter_map(|i| word(8 + i * 16)).sum()
}

/// The device the system records from by default.
pub(super) fn default_input_device() -> Option<AudioObjectID> {
    let addr = AudioObjectPropertyAddress {
        m_selector: K_AUDIO_HARDWARE_PROPERTY_DEFAULT_INPUT_DEVICE,
        m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
        m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
    };
    let mut device: AudioObjectID = 0;
    let mut size = size_of::<AudioObjectID>() as u32;
    // SAFETY: a stack `AudioObjectID` of the size given.
    let status = unsafe {
        AudioObjectGetPropertyData(
            K_AUDIO_OBJECT_SYSTEM_OBJECT,
            &addr,
            0,
            ptr::null(),
            &mut size,
            (&raw mut device).cast::<c_void>(),
        )
    };
    (status == 0 && device != 0).then_some(device)
}

/// Every audio device CoreAudio knows.
fn all_devices() -> Vec<AudioObjectID> {
    let addr = AudioObjectPropertyAddress {
        m_selector: K_AUDIO_HARDWARE_PROPERTY_DEVICES,
        m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
        m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
    };
    let mut size = 0u32;
    // SAFETY: `size` is a stack u32.
    if unsafe {
        AudioObjectGetPropertyDataSize(K_AUDIO_OBJECT_SYSTEM_OBJECT, &addr, 0, ptr::null(), &mut size)
    } != 0
    {
        return Vec::new();
    }
    let mut ids = vec![0 as AudioObjectID; size as usize / size_of::<AudioObjectID>()];
    // SAFETY: `ids` holds the `size` bytes.
    let status = unsafe {
        AudioObjectGetPropertyData(
            K_AUDIO_OBJECT_SYSTEM_OBJECT,
            &addr,
            0,
            ptr::null(),
            &mut size,
            ids.as_mut_ptr().cast::<c_void>(),
        )
    };
    if status != 0 { Vec::new() } else { ids }
}

/// The Mac's microphones: each one's ID is its CoreAudio UID, which stays the
/// same across restarts and replugging, and the one the system records from by
/// default is marked.
pub fn input_devices() -> Vec<nectarlink_core::AudioOutputDevice> {
    let default = default_input_device();
    all_devices()
        .into_iter()
        .filter(|&device| input_channels(device) > 0)
        .filter_map(|device| {
            let id = device_string(device, K_AUDIO_DEVICE_PROPERTY_DEVICE_UID)?;
            let name = device_string(device, K_AUDIO_OBJECT_PROPERTY_NAME).unwrap_or_else(|| id.clone());
            Some(nectarlink_core::AudioOutputDevice { id, name, is_default: Some(device) == default })
        })
        .collect()
}

const K_AUDIO_DEVICE_PROPERTY_NOMINAL_SAMPLE_RATE: u32 = u32::from_be_bytes(*b"nsrt");
const K_AUDIO_DEVICE_PROPERTY_TRANSPORT_TYPE: u32 = u32::from_be_bytes(*b"tran");
const K_AUDIO_DEVICE_TRANSPORT_BLUETOOTH: u32 = u32::from_be_bytes(*b"blue");
const K_AUDIO_DEVICE_TRANSPORT_BLUETOOTH_LE: u32 = u32::from_be_bytes(*b"blea");

/// What a microphone gives before NectarLink converts it to the call's format.
#[derive(Debug, Clone, PartialEq)]
pub struct InputFormat {
    pub name: String,
    /// The device's own sample rate (a Bluetooth headset's microphone runs at 8 or 16 kHz).
    pub rate: u32,
    pub channels: u32,
    pub bluetooth: bool,
}

/// The microphone with CoreAudio UID `uid`, or the system's default one when
/// it's `None` or gone: its name and own format.
pub fn input_format(uid: Option<&str>) -> Option<InputFormat> {
    let by_uid = uid.and_then(|uid| {
        all_devices().into_iter().find(|&d| {
            input_channels(d) > 0
                && device_string(d, K_AUDIO_DEVICE_PROPERTY_DEVICE_UID).as_deref() == Some(uid)
        })
    });
    let device = by_uid.or_else(default_input_device)?;
    let rate = {
        let addr = AudioObjectPropertyAddress {
            m_selector: K_AUDIO_DEVICE_PROPERTY_NOMINAL_SAMPLE_RATE,
            m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
            m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
        };
        let (mut rate, mut size) = (0f64, size_of::<f64>() as u32);
        // SAFETY: a stack f64 of the size given.
        let status = unsafe {
            AudioObjectGetPropertyData(
                device,
                &addr,
                0,
                ptr::null(),
                &mut size,
                (&raw mut rate).cast::<c_void>(),
            )
        };
        if status == 0 { rate.round() as u32 } else { 0 }
    };
    let transport = {
        let addr = AudioObjectPropertyAddress {
            m_selector: K_AUDIO_DEVICE_PROPERTY_TRANSPORT_TYPE,
            m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
            m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
        };
        let (mut kind, mut size) = (0u32, size_of::<u32>() as u32);
        // SAFETY: a stack u32 of the size given.
        let status = unsafe {
            AudioObjectGetPropertyData(
                device,
                &addr,
                0,
                ptr::null(),
                &mut size,
                (&raw mut kind).cast::<c_void>(),
            )
        };
        if status == 0 { kind } else { 0 }
    };
    Some(InputFormat {
        name: device_string(device, K_AUDIO_OBJECT_PROPERTY_NAME).unwrap_or_default(),
        rate,
        channels: input_channels(device),
        bluetooth: transport == K_AUDIO_DEVICE_TRANSPORT_BLUETOOTH
            || transport == K_AUDIO_DEVICE_TRANSPORT_BLUETOOTH_LE,
    })
}

/// The system's input volume (0 to 100), which sets how loud every microphone is.
pub fn input_volume() -> Option<u8> {
    mic_volume()
}

enum Notice {
    /// A volume or mute changed.
    Volume,
    /// Devices changed; the default one may be different now.
    Devices,
    /// Other volumes are to be followed now ([`watch_outputs`]).
    Outputs,
}

/// Where [`watch`]'s thread takes its notices.
static WATCH: Mutex<Option<mpsc::Sender<Notice>>> = Mutex::new(None);
/// Whether the volume of every output is followed, not just the default one's.
static EVERY_OUTPUT: AtomicBool = AtomicBool::new(false);

fn tell(notice: Notice) {
    if let Some(watch) = WATCH.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = watch.send(notice);
    }
}

/// Called by CoreAudio, on a thread of its own. Uses only statics, so it's
/// fine for one that was on its way to arrive after it was removed.
unsafe extern "C" fn heard(
    object: AudioObjectID,
    _number_addresses: u32,
    _addresses: *const AudioObjectPropertyAddress,
    _client_data: *mut c_void,
) -> OSStatus {
    tell(if object == K_AUDIO_OBJECT_SYSTEM_OBJECT { Notice::Devices } else { Notice::Volume });
    0
}

/// Starts or stops listening to one property.
fn listen(object: AudioObjectID, address: AudioObjectPropertyAddress, on: bool) {
    // SAFETY: `address` lives through the call, and `heard` is a function
    // that takes no client data.
    let status = unsafe {
        if on {
            AudioObjectAddPropertyListener(object, &address, heard, ptr::null_mut())
        } else {
            AudioObjectRemovePropertyListener(object, &address, heard, ptr::null_mut())
        }
    };
    // One that was unplugged has nothing left to stop.
    if status != 0 && on {
        tracing::debug!(status, "can't follow a sound property");
    }
}

fn listen_to_volume(dev: AudioObjectID, on: bool) {
    for selector in [K_AUDIO_DEVICE_PROPERTY_VOLUME_SCALAR, K_AUDIO_DEVICE_PROPERTY_MUTE] {
        let address = AudioObjectPropertyAddress {
            m_selector: selector,
            m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_OUTPUT,
            m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_WILDCARD,
        };
        listen(dev, address, on);
    }
}

/// Follows the volume and mute of every output while `on`: a phone looks at
/// them (#1731).
pub fn watch_outputs(on: bool) {
    EVERY_OUTPUT.store(on, Ordering::Release);
    tell(Notice::Outputs);
}

/// Calls `changed` (on a worker thread, a moment after a burst of changes)
/// when an output is plugged in or out, another becomes the default, or the
/// default one's volume or mute changes; and for any output's while
/// [`watch_outputs`] asks for it. Nothing runs while nothing changes.
pub fn watch(changed: fn()) {
    let (tx, rx) = mpsc::channel();
    {
        let mut watch = WATCH.lock().unwrap_or_else(|e| e.into_inner());
        if watch.is_some() {
            return;
        }
        *watch = Some(tx);
    }
    std::thread::Builder::new().name("audio-watch".into()).spawn(move || watch_thread(&rx, changed)).ok();
}

/// How long changes have to stop for, and the most a burst is waited out for:
/// a slider that's dragged for long still shows where it is.
const SETTLE: Duration = Duration::from_millis(150);
const SETTLE_MOST: Duration = Duration::from_millis(500);

fn watch_thread(rx: &mpsc::Receiver<Notice>, changed: fn()) {
    for selector in [K_AUDIO_HARDWARE_PROPERTY_DEVICES, K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE] {
        let address = AudioObjectPropertyAddress {
            m_selector: selector,
            m_scope: K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
            m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
        };
        listen(K_AUDIO_OBJECT_SYSTEM_OBJECT, address, true);
    }
    // The outputs whose volume is followed.
    let mut watched: Vec<AudioObjectID> = Vec::new();
    let rewatch = |watched: &mut Vec<AudioObjectID>| {
        let wanted = if EVERY_OUTPUT.load(Ordering::Acquire) {
            output_ids()
        } else {
            default_output_device().into_iter().collect()
        };
        for dev in watched.iter().filter(|dev| !wanted.contains(dev)) {
            listen_to_volume(*dev, false);
        }
        for dev in wanted.iter().filter(|dev| !watched.contains(dev)) {
            listen_to_volume(*dev, true);
        }
        *watched = wanted;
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
        let mut devices_changed = matches!(first, Notice::Devices);
        let since = Instant::now();
        while let Some(left) = SETTLE_MOST.checked_sub(since.elapsed())
            && let Ok(next) = rx.recv_timeout(left.min(SETTLE))
        {
            devices_changed |= !matches!(next, Notice::Volume);
        }
        if devices_changed {
            rewatch(&mut watched);
        }
        changed();
    }
}

#[allow(dead_code)]
pub fn start(_on_changed: impl Fn() + Send + Sync + 'static) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaker_state_parses_volume_and_mute() {
        assert_eq!(parse_speaker_state("25 false"), Some((25, false)));
        assert_eq!(parse_speaker_state("100 true\n"), Some((100, true)));
        assert_eq!(parse_speaker_state("0 false"), Some((0, false)));
        assert_eq!(parse_speaker_state(""), None);
        assert_eq!(parse_speaker_state("invalid"), None);
    }

    #[test]
    fn query_live_speaker_state() {
        if let Some((vol, _muted)) = speaker_state() {
            assert!(vol <= 100);
        }
        assert!(mic_volume().is_none_or(|vol| vol <= 100));
    }

    #[test]
    fn lists_the_outputs_without_changing_them() {
        let outputs = outputs();
        assert!(outputs.iter().filter(|o| o.is_default).count() <= 1);
        for o in &outputs {
            assert!(!o.id.is_empty() && !o.name.is_empty());
            assert!(o.volume.is_none_or(|level| level <= 100));
        }
        assert!(set_output_volume("not-a-device", 10).is_err());
        assert!(set_output_mute("not-a-device", true).is_err());
        assert!(set_default_output_device("not-a-device").is_err());
    }

    #[test]
    fn coreaudio_reads_speaker_state_when_device_present() {
        if default_output_device().is_some()
            && let Some((vol, _muted)) = coreaudio_speaker_state()
        {
            assert!(vol <= 100);
        }
    }
}
