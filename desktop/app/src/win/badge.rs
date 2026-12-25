// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The count of what's waiting (`app_badge`) on Windows: a red dot on the
//! taskbar button (the overlay icon), and one on the tray icon (`tray`). A
//! taskbar button is made when its window is shown, and again after Explorer
//! restarts, and starts without the overlay: `NativeWindow` tells
//! [`nl_win_taskbar_button_created`] when that happens.

#![allow(unsafe_code)]

use std::sync::atomic::{AtomicU32, Ordering};

use windows::{
    Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::{
            Shell::{ITaskbarList3, TaskbarList},
            WindowsAndMessaging::{DestroyIcon, HICON},
        },
    },
    core::{HSTRING, PCWSTR},
};

use super::{tray, with_com};
use crate::i18n::tr;

/// What's waiting, as last given.
static COUNT: AtomicU32 = AtomicU32::new(0);

/// Shows `count` on the tray icon and the taskbar button; nothing for 0. From
/// any thread: the tray thread draws both.
pub fn set(count: u32) {
    COUNT.store(count, Ordering::Release);
    tray::set_badge(count > 0);
}

/// Puts the overlay on the main window's taskbar button, or takes it off.
/// On the thread that owns the window.
pub(super) fn apply_overlay() {
    let Some(window) = tray::main_window() else { return };
    let count = COUNT.load(Ordering::Acquire);
    with_com(|| {
        // SAFETY: `ITaskbarList3` calls on an apartment-initialized thread with
        // a window of this process; Explorer copies the icon, which is ours to
        // destroy after the call.
        unsafe {
            let list: windows::core::Result<ITaskbarList3> =
                CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER);
            let Ok(list) = list else { return };
            if list.HrInit().is_err() {
                return;
            }
            if count == 0 {
                let _ = list.SetOverlayIcon(window, HICON::default(), PCWSTR::null());
                return;
            }
            let size = tray::small_icon_size();
            let Ok(icon) = tray::icon_from_rgba(&crate::mark::badge_disc(size), size) else { return };
            let described = HSTRING::from(tr!("Badge", "Texts and missed calls waiting: %1", count));
            let _ = list.SetOverlayIcon(window, icon, &described);
            let _ = DestroyIcon(icon);
        }
    });
}

/// Called by `NativeWindow` when Windows has made the taskbar button of a
/// NectarLink window (`TaskbarButtonCreated`), on the GUI thread.
#[unsafe(no_mangle)]
pub extern "C" fn nl_win_taskbar_button_created() {
    apply_overlay();
}
