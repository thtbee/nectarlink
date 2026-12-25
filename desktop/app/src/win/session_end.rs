// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Hears from Windows that the session ends (shutdown, restart, signing out).
//!
//! Windows tells every top-level window, one after the other, and ends the
//! program once they've all answered. A hidden window on a thread of its own
//! hears it whatever the app's own windows and their thread are doing, and
//! its answer waits until [`crate::session_end`] has saved.

#![allow(unsafe_code)]

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DispatchMessageW, ENDSESSION_CLOSEAPP, GetMessageW, MSG,
            RegisterClassExW, WINDOW_EX_STYLE, WM_ENDSESSION, WNDCLASSEXW, WS_OVERLAPPED,
        },
    },
    core::w,
};

/// Listens for as long as the app runs.
pub fn watch() {
    let spawned = std::thread::Builder::new().name("session-watch".into()).spawn(|| {
        if let Err(e) = listen() {
            tracing::warn!(error = %e, "Windows can't say when the session ends");
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "Windows can't say when the session ends");
    }
}

fn listen() -> windows::core::Result<()> {
    // SAFETY: class registration, a window that's never shown (a message-only
    // one isn't told), and a plain message loop for this thread.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: w!("Nectarlink.Session"),
            ..Default::default()
        };
        RegisterClassExW(&class);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("Nectarlink.Session"),
            w!("NectarLink session"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

/// What a `WM_ENDSESSION` asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    /// Another program called it off.
    Nothing,
    /// The session ends.
    End,
    /// Only this program is closed, for an installer that needs its files.
    Close,
}

fn asked(ending: usize, flags: isize) -> Asked {
    if ending == 0 {
        Asked::Nothing
    } else if flags as u32 & ENDSESSION_CLOSEAPP != 0 {
        Asked::Close
    } else {
        Asked::End
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_ENDSESSION {
        // A panic may not go on into Windows.
        let _ = std::panic::catch_unwind(|| match asked(wparam.0, lparam.0) {
            Asked::Nothing => {}
            Asked::End => crate::session_end::ending(),
            Asked::Close => crate::session_end::save(),
        });
        return LRESULT(0);
    }
    // SAFETY: default handling for everything else; it says yes when Windows
    // asks whether the session may end.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{ENDSESSION_CRITICAL, ENDSESSION_LOGOFF};

    #[test]
    fn only_a_session_that_ends_counts_as_a_shutdown() {
        assert_eq!(asked(1, 0), Asked::End, "shutting down or restarting");
        assert_eq!(asked(1, ENDSESSION_LOGOFF as i32 as isize), Asked::End, "signing out");
        assert_eq!(asked(1, ENDSESSION_LOGOFF as isize), Asked::End);
        assert_eq!(asked(1, ENDSESSION_CRITICAL as isize), Asked::End);
        assert_eq!(asked(1, ENDSESSION_CLOSEAPP as isize), Asked::Close);
        assert_eq!(asked(0, 0), Asked::Nothing);
    }
}
