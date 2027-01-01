// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! An update nobody asked for waits while this event is there: the app holds it while somebody uses
//! the PC again (its `win/setup_asks.rs`), and the update task looks for it right before setup.

#![allow(unsafe_code)]

use windows::{
    Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenEventW, SYNCHRONIZATION_SYNCHRONIZE},
    },
    core::HSTRING,
};

pub fn name() -> String {
    format!("{}.UpdateWaits", super::scope::events())
}

/// Whether some copy has the update task wait.
pub fn update_held() -> bool {
    is_there(&name())
}

/// Whether there's an event by this name that this account may open.
pub fn is_there(name: &str) -> bool {
    // SAFETY: a plain call with a valid name; the handle is closed right away.
    match unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, &HSTRING::from(name)) } {
        Ok(event) => {
            // SAFETY: opened above.
            let _ = unsafe { CloseHandle(event) };
            true
        }
        Err(_) => false,
    }
}
