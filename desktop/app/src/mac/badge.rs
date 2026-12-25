// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The count of what's waiting (`app_badge`) on the Dock icon and beside the
//! menu bar item's icon, drawn by `mac_status_item.mm`.

/// Shows `count` on the Dock icon and the menu bar item; nothing for 0.
#[allow(unsafe_code)]
pub fn set(count: u32) {
    let label = std::ffi::CString::new(crate::app_badge::label(count)).unwrap_or_default();
    // SAFETY: a NUL-terminated string that outlives the call, which copies it
    // and hops to the main thread.
    unsafe { super::nl_mac_set_badge(label.as_ptr()) };
}
