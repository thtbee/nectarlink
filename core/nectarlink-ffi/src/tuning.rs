// SPDX-License-Identifier: MPL-2.0
//! The phone's side of `NECTARLINK_CONGESTION`: a phone app has no environment
//! to set, so for a measurement it's a system property only adb can set.
//! `adb shell setprop debug.nectarlink.congestion newreno`, then start the app
//! again; gone after the phone restarts. See docs/technical/transfer-speed.md.

/// The settings to start with.
pub(crate) fn transport() -> nectarlink_core::TransportTuning {
    nectarlink_core::TransportTuning::parse(property(c"debug.nectarlink.congestion").as_deref(), None)
}

#[cfg(target_os = "android")]
fn property(name: &std::ffi::CStr) -> Option<String> {
    let mut value = [0u8; libc::PROP_VALUE_MAX as usize];
    // SAFETY: `name` ends in NUL, and `value` has the PROP_VALUE_MAX bytes the call may write.
    #[allow(unsafe_code)]
    let len = unsafe { libc::__system_property_get(name.as_ptr(), value.as_mut_ptr().cast()) };
    let value = value.get(..usize::try_from(len).ok()?)?;
    (!value.is_empty()).then(|| String::from_utf8_lossy(value).into_owned())
}

#[cfg(not(target_os = "android"))]
fn property(_name: &std::ffi::CStr) -> Option<String> {
    None
}
