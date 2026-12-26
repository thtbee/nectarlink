// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The doorbell's Bluetooth service on macOS, through Objective-C
//! (`cpp/mac_doorbell.mm`). macOS asks the user itself when an iPhone wants to
//! pair, and takes no service data in an advertisement.

#![allow(unsafe_code)]

use std::{
    ffi::{CStr, CString, c_char},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use nectarlink_iphone_radio::doorbell::{Bell, CantServe, Desk, Ids};

unsafe extern "C" {
    fn mac_doorbell_start(service: *const c_char, ring: *const c_char, hello: *const c_char);
    fn mac_doorbell_stop();
    fn mac_doorbell_state() -> i32;
    fn mac_doorbell_ring(to: *const c_char, bytes: *const u8, length: usize);
}

/// How long macOS may take to say what Bluetooth can do.
const STARTS_WITHIN: Duration = Duration::from_secs(8);

/// Who hears what iPhones do, while the service runs.
static DESK: Mutex<Option<Arc<dyn Desk>>> = Mutex::new(None);

fn desk() -> MutexGuard<'static, Option<Arc<dyn Desk>>> {
    DESK.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the shim says, as `mac_doorbell_state` numbers it; `None` while it starts.
fn state(raw: i32) -> Option<Result<(), CantServe>> {
    Some(match raw {
        1 => Ok(()),
        2 => Err(CantServe::Off),
        3 => Err(CantServe::Missing),
        4 => Err(CantServe::Failed("macOS didn't take the service".into())),
        _ => return None,
    })
}

/// Text from the shim.
///
/// # Safety
/// `text` is null or a C string that outlives the call.
unsafe fn text(text: *const c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: as above.
    unsafe { CStr::from_ptr(text) }.to_str().ok().map(str::to_owned)
}

#[unsafe(no_mangle)]
extern "C" fn nectarlink_doorbell_hello(from: *const c_char, bytes: *const u8, length: usize) -> bool {
    let Some(desk) = desk().clone() else { return false };
    if bytes.is_null() || length == 0 {
        return false;
    }
    // SAFETY: the shim gives a C string and `length` bytes that outlive the call.
    let (from, hello) = unsafe { (text(from), std::slice::from_raw_parts(bytes, length)) };
    from.is_some_and(|from| desk.hello(&from, hello))
}

#[unsafe(no_mangle)]
extern "C" fn nectarlink_doorbell_gone(from: *const c_char) {
    let Some(desk) = desk().clone() else { return };
    // SAFETY: the shim gives a C string that outlives the call.
    if let Some(from) = unsafe { text(from) } {
        desk.gone(&from);
    }
}

struct MacBell;

/// Starts the service. Blocks until macOS says how that went.
pub fn serve(ids: Ids, hears: Arc<dyn Desk>) -> Result<Box<dyn Bell>, CantServe> {
    let c = |text: &str| CString::new(text).map_err(|e| CantServe::Failed(e.to_string()));
    let (service, ring, hello) = (c(ids.service)?, c(ids.ring)?, c(ids.hello)?);
    *desk() = Some(hears);
    // From here on dropping it ends the service.
    let bell = MacBell;
    // SAFETY: C strings that outlive the call; the shim copies them.
    unsafe { mac_doorbell_start(service.as_ptr(), ring.as_ptr(), hello.as_ptr()) };
    let until = Instant::now() + STARTS_WITHIN;
    loop {
        // SAFETY: takes nothing and returns a number.
        if let Some(state) = state(unsafe { mac_doorbell_state() }) {
            return state.map(|()| Box::new(bell) as Box<dyn Bell>);
        }
        if Instant::now() >= until {
            // The user hasn't answered whether NectarLink may use Bluetooth.
            return Err(CantServe::Off);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

impl Bell for MacBell {
    /// macOS has one way of advertising only.
    fn show(&self, _on: bool) {}

    fn ring(&self, to: &str, ring: &[u8]) -> bool {
        let Ok(to) = CString::new(to) else { return false };
        // SAFETY: a C string and bytes that outlive the call; the shim copies them.
        unsafe { mac_doorbell_ring(to.as_ptr(), ring.as_ptr(), ring.len()) };
        true
    }

    fn works(&self) -> bool {
        // SAFETY: takes nothing and returns a number.
        matches!(state(unsafe { mac_doorbell_state() }), Some(Ok(())))
    }
}

impl Drop for MacBell {
    fn drop(&mut self) {
        // SAFETY: takes nothing.
        unsafe { mac_doorbell_stop() };
        *desk() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_macos_says_becomes_a_reason() {
        assert_eq!(state(0), None, "not known yet");
        assert_eq!(state(1), Some(Ok(())));
        assert_eq!(state(2), Some(Err(CantServe::Off)));
        assert_eq!(state(3), Some(Err(CantServe::Missing)));
        assert!(matches!(state(4), Some(Err(CantServe::Failed(_)))));
        // Nobody listens: nothing is known, and nothing breaks.
        assert!(!nectarlink_doorbell_hello(c"x".as_ptr(), [1_u8].as_ptr(), 1));
        nectarlink_doorbell_gone(c"x".as_ptr());
    }
}
