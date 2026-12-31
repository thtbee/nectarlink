// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Whether something of the app's own may pop up on the screen now: not while
//! Windows' Do Not Disturb is on, nor over a full-screen app.

#![allow(unsafe_code)]

use windows::{
    UI::Notifications::{ToastNotificationManager, ToastNotificationMode},
    Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
    core::{s, w},
};

/// Whether Do Not Disturb (Focus assist on Windows 10) is on, by hand or by one of its rules.
pub fn do_not_disturb() -> bool {
    match ToastNotificationManager::GetDefault().and_then(|m| m.NotificationMode()) {
        Ok(mode) => mode != ToastNotificationMode::Unrestricted,
        // Windows 10 doesn't have it.
        Err(_) => focus_assist().is_some_and(|level| level != 0),
    }
}

/// Windows 10's Focus assist: 0 off, 1 priority only, 2 alarms only. There's no
/// documented way to ask, but Windows keeps it in a state any program may read.
fn focus_assist() -> Option<u32> {
    type Query = unsafe extern "system" fn(
        *const u64,
        *const core::ffi::c_void,
        *const core::ffi::c_void,
        *mut u32,
        *mut core::ffi::c_void,
        *mut u32,
    ) -> i32;
    /// `WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED`.
    const STATE: u64 = 0x0D83_063E_A3BF_1C75;
    // SAFETY: the function is looked up in ntdll, which is always loaded, and
    // called by the signature it has had since Windows 8; every pointer is to
    // a local of the size given.
    unsafe {
        let ntdll = GetModuleHandleW(w!("ntdll.dll")).ok()?;
        let query = GetProcAddress(ntdll, s!("NtQueryWnfStateData"))?;
        let query = std::mem::transmute::<unsafe extern "system" fn() -> isize, Query>(query);
        let (mut stamp, mut level, mut size) = (0u32, 0u32, size_of::<u32>() as u32);
        let status = query(
            &STATE,
            std::ptr::null(),
            std::ptr::null(),
            &mut stamp,
            (&mut level as *mut u32).cast(),
            &mut size,
        );
        (status == 0 && size as usize == size_of::<u32>()).then_some(level)
    }
}

/// Whether a game, a film or a presentation has the main monitor.
pub fn full_screen() -> bool {
    super::tray::is_fullscreen_app_active() || super::island_aware::main_monitor_is_covered()
}

/// Windows tells.
pub fn tells_full_screen() -> bool {
    true
}
