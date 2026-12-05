// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows' secure desktop (#1110). A User Account Control prompt, the
//! Ctrl+Alt+Del screen and the lock screen show on a desktop of their own
//! (Winlogon) that an app running as the user can neither capture nor send
//! input to. While it's up, sharing the screen holds its last picture and
//! tells the phone why, and the phone's taps and keys wait. Once the user's
//! own desktop is back, both pick up again by themselves.

use windows::{
    Win32::{Foundation::E_ACCESSDENIED, Graphics::Dxgi::DXGI_ERROR_ACCESS_LOST},
    core::HRESULT,
};

/// Which desktop takes the PC's input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputDesktop {
    /// The user's own desktop, the one this app runs on.
    Default,
    /// Another desktop: Winlogon (a UAC prompt, Ctrl+Alt+Del, the lock screen)
    /// or one an app made. Nothing here can capture it or send input to it.
    Secure,
}

/// `ERROR_ACCESS_DENIED`: what opening the Winlogon desktop gives an app
/// running as the user.
const ERROR_ACCESS_DENIED: i32 = 5;

/// The desktop taking the PC's input now.
pub fn input_desktop() -> InputDesktop {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenInputDesktop(flags: u32, inherit: i32, access: u32) -> isize;
        fn CloseDesktop(desktop: isize) -> i32;
        fn GetUserObjectInformationW(
            object: isize,
            index: i32,
            info: *mut std::ffi::c_void,
            length: u32,
            needed: *mut u32,
        ) -> i32;
    }
    const DESKTOP_READOBJECTS: u32 = 0x0001;
    const UOI_NAME: i32 = 2;
    // SAFETY: the handle is checked, used for one query into a buffer of the
    // size passed with it, and closed here.
    let opened = unsafe {
        let desktop = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if desktop == 0 {
            Err(std::io::Error::last_os_error().raw_os_error().unwrap_or(0))
        } else {
            let mut name = [0u16; 64];
            let mut needed = 0u32;
            let read = GetUserObjectInformationW(
                desktop,
                UOI_NAME,
                name.as_mut_ptr().cast(),
                std::mem::size_of_val(&name) as u32,
                &mut needed,
            ) != 0;
            CloseDesktop(desktop);
            Ok(read.then(|| {
                let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
                String::from_utf16_lossy(&name[..len])
            }))
        }
    };
    classify(opened)
}

/// What opening the input desktop said: its name (`None` when it couldn't
/// be read), or the Windows error. Only a clear answer counts as the secure
/// desktop; anything unclear keeps sharing as it always has.
fn classify(opened: Result<Option<String>, i32>) -> InputDesktop {
    match opened {
        Ok(Some(name)) if !name.eq_ignore_ascii_case("Default") => InputDesktop::Secure,
        Ok(_) => InputDesktop::Default,
        Err(ERROR_ACCESS_DENIED) => InputDesktop::Secure,
        Err(_) => InputDesktop::Default,
    }
}

/// Whether a desktop duplication error can come from a switch of desktop,
/// so the input desktop is worth a look before falling back to another way
/// of capturing: a switch loses the duplication (`DXGI_ERROR_ACCESS_LOST`),
/// and a new one can't start on the secure desktop (`E_ACCESSDENIED`).
pub fn may_be_desktop_switch(code: HRESULT) -> bool {
    code == DXGI_ERROR_ACCESS_LOST || code == E_ACCESSDENIED
}

/// Follows whether the secure desktop is up, and says when that changes.
#[derive(Debug, Default)]
pub struct Watch {
    shown: bool,
}

/// What changed since the last look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The secure desktop came up.
    Shown,
    /// The user's own desktop is back.
    Gone,
}

impl Watch {
    /// A watch that hasn't seen the secure desktop.
    pub const fn new() -> Self {
        Self { shown: false }
    }

    /// Notes what a look found: `shown` when the secure desktop is up.
    pub fn observe(&mut self, shown: bool) -> Option<Change> {
        if shown == self.shown {
            return None;
        }
        self.shown = shown;
        Some(if shown { Change::Shown } else { Change::Gone })
    }

    /// Whether the secure desktop was up at the last look.
    pub fn shown(&self) -> bool {
        self.shown
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_WAIT_TIMEOUT};

    use super::*;

    #[test]
    fn only_the_users_own_desktop_counts_as_its_own() {
        assert_eq!(classify(Ok(Some("Default".into()))), InputDesktop::Default);
        assert_eq!(classify(Ok(Some("default".into()))), InputDesktop::Default);
        assert_eq!(classify(Ok(Some("Winlogon".into()))), InputDesktop::Secure);
        assert_eq!(classify(Ok(Some("Screen-saver".into()))), InputDesktop::Secure);
    }

    #[test]
    fn a_desktop_this_app_may_not_open_is_the_secure_one() {
        assert_eq!(classify(Err(ERROR_ACCESS_DENIED)), InputDesktop::Secure);
    }

    #[test]
    fn an_unclear_answer_keeps_sharing() {
        // A name that couldn't be read, or another failure (no input desktop
        // in a disconnected session): as before, never held for nothing.
        assert_eq!(classify(Ok(None)), InputDesktop::Default);
        assert_eq!(classify(Err(6)), InputDesktop::Default);
        assert_eq!(classify(Err(0)), InputDesktop::Default);
    }

    #[test]
    fn losing_the_duplication_or_access_to_it_can_mean_a_switch() {
        assert!(may_be_desktop_switch(DXGI_ERROR_ACCESS_LOST));
        assert!(may_be_desktop_switch(E_ACCESSDENIED));
        assert!(!may_be_desktop_switch(DXGI_ERROR_WAIT_TIMEOUT));
        assert!(!may_be_desktop_switch(DXGI_ERROR_DEVICE_REMOVED));
    }

    #[test]
    fn the_watch_says_each_change_once() {
        let mut watch = Watch::default();
        assert!(!watch.shown());
        assert_eq!(watch.observe(false), None);
        assert_eq!(watch.observe(true), Some(Change::Shown));
        assert!(watch.shown());
        assert_eq!(watch.observe(true), None);
        assert_eq!(watch.observe(false), Some(Change::Gone));
        assert!(!watch.shown());
        assert_eq!(watch.observe(false), None);
        // A prompt again later is a new change.
        assert_eq!(watch.observe(true), Some(Change::Shown));
    }
}
