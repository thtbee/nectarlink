// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! One NectarLink per user session and data folder. A second launch (from
//! the Start menu, a shortcut or Explorer's "Send to") leaves its request
//! (`crate::launch`), wakes the running one with [`wake`] and exits. Asking it
//! to quit leaves nothing in the data folder ([`ask_to_quit`]).

#![allow(unsafe_code)]

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
};

use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, GetLastError,
            HANDLE, HLOCAL, LocalFree, WAIT_OBJECT_0,
        },
        Security::{
            Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
            PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
        },
        System::Threading::{
            CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, OpenMutexW,
            SYNCHRONIZATION_SYNCHRONIZE, SetEvent, WaitForSingleObject,
        },
        UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow},
    },
    core::HSTRING,
};

/// Held for the lifetime of the primary instance.
#[derive(Debug)]
pub struct PrimaryInstance {
    mutex: HANDLE,
    activate: HANDLE,
    quit: HANDLE,
}

// SAFETY: kernel handles are usable from any thread.
unsafe impl Send for PrimaryInstance {}
// SAFETY: as above; the handles are only waited on and closed.
unsafe impl Sync for PrimaryInstance {}

#[derive(Debug)]
pub enum Instance {
    Primary(PrimaryInstance),
    /// Another instance is running.
    Secondary,
}

/// The names of the lock and of the events that wake its holder and have it quit.
struct Names {
    mutex: HSTRING,
    activate: HSTRING,
    quit: HSTRING,
}

/// Object names are per session ("Local\") and per data folder, so dev
/// builds with their own `--data-dir` can run side by side.
fn names(data_dir: &Path) -> Names {
    let mut hasher = DefaultHasher::new();
    data_dir.to_string_lossy().to_lowercase().hash(&mut hasher);
    let tag = format!("{:016x}", hasher.finish());
    Names {
        mutex: HSTRING::from(format!(r"Local\Nectarlink.Desktop.{tag}")),
        activate: HSTRING::from(format!(r"Local\Nectarlink.Desktop.Activate.{tag}")),
        quit: HSTRING::from(format!(r"Local\Nectarlink.Desktop.Quit.{tag}")),
    }
}

struct SecurityDescriptor(PSECURITY_DESCRIPTOR);

impl Drop for SecurityDescriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

/// Builds a security descriptor granting the current user, SYSTEM, and
/// Administrators full access with a Medium integrity label so a non-elevated
/// second launch can still open and signal an elevated primary instance.
fn current_user_security_descriptor() -> Option<SecurityDescriptor> {
    let sid = super::unlock::current_user_sid()?;
    if !sid.starts_with("S-") || sid.len() <= 2 || !sid[2..].bytes().all(|b| b.is_ascii_digit() || b == b'-') {
        return None;
    }
    for sddl in [
        format!("D:P(A;;GA;;;{sid})(A;;GA;;;SY)(A;;GA;;;BA)S:(ML;;NW;;;ME)"),
        format!("D:P(A;;GA;;;{sid})(A;;GA;;;SY)(A;;GA;;;BA)"),
    ] {
        let wide = HSTRING::from(sddl);
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `descriptor` is freed in `SecurityDescriptor::drop`.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &wide,
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
        }
        .is_ok()
        {
            return Some(SecurityDescriptor(descriptor));
        }
    }
    None
}

pub fn acquire(data_dir: &Path) -> windows::core::Result<Instance> {
    let names = names(data_dir);
    let sd = current_user_security_descriptor();
    let sa = sd.as_ref().map(|d| SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: d.0.0,
        bInheritHandle: false.into(),
    });
    let sa_ptr = sa.as_ref().map(std::ptr::from_ref);
    // SAFETY: plain kernel object calls with valid names; `sa` and `sd` outlive
    // the calls; handles are closed in Drop (or below for the secondary instance).
    unsafe {
        let mutex = match CreateMutexW(sa_ptr, true, &names.mutex) {
            Ok(m) => m,
            // An older elevated copy holds the mutex without a Medium-IL label.
            Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => {
                return Ok(Instance::Secondary);
            }
            Err(e) => return Err(e),
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(mutex);
            return Ok(Instance::Secondary);
        }
        // Auto-reset: each SetEvent wakes the waiter once.
        let activate = CreateEventW(sa_ptr, false, false, &names.activate).inspect_err(|_| {
            let _ = CloseHandle(mutex);
        })?;
        let quit = CreateEventW(sa_ptr, false, false, &names.quit).inspect_err(|_| {
            let _ = CloseHandle(activate);
            let _ = CloseHandle(mutex);
        })?;
        Ok(Instance::Primary(PrimaryInstance { mutex, activate, quit }))
    }
}

/// Whether a copy holds `data_dir` now, or `None` when Windows can't say. For
/// when [`acquire`] fails: looking makes no new object.
pub fn is_held(data_dir: &Path) -> Option<bool> {
    let mutex_name = names(data_dir).mutex;
    // SAFETY: a plain kernel object call; the handle is closed right away.
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &mutex_name) } {
        Ok(mutex) => {
            // SAFETY: opened above.
            let _ = unsafe { CloseHandle(mutex) };
            Some(true)
        }
        Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Some(false),
        Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => Some(true),
        Err(_) => None,
    }
}

/// Wakes the running instance (after leaving it a request).
pub fn wake(data_dir: &Path) {
    let event_name = names(data_dir).activate;
    // SAFETY: plain kernel object calls; the handle is closed right away.
    unsafe {
        // We were just launched by the user, so we may take the foreground;
        // pass that right on so the running instance's window comes to the
        // front instead of only flashing.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        if let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, &event_name) {
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
        }
    }
}

/// Asks the copy that holds `data_dir` to quit, without a request file. False
/// when there's none, or one from before 0.1.8, which only reads requests.
pub fn ask_to_quit(data_dir: &Path) -> bool {
    let event_name = names(data_dir).quit;
    // SAFETY: plain kernel object calls; the handle is closed right away.
    unsafe {
        let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, &event_name) else { return false };
        let asked = SetEvent(event).is_ok();
        let _ = CloseHandle(event);
        asked
    }
}

impl PrimaryInstance {
    /// Calls `on_activate` (on a background thread) whenever another launch
    /// wakes this instance.
    pub fn watch(&'static self, on_activate: impl Fn() + Send + 'static) {
        let spawned = std::thread::Builder::new().name("single-instance".into()).spawn(move || {
            loop {
                // SAFETY: the event handle lives as long as `self` ('static).
                let woke = unsafe { WaitForSingleObject(self.activate, INFINITE) };
                if woke != WAIT_OBJECT_0 {
                    return;
                }
                on_activate();
            }
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "can't watch for other launches");
        }
    }

    /// Calls `on_quit` (on a background thread) once another launch asks this
    /// instance to quit ([`ask_to_quit`]).
    pub fn watch_quit(&'static self, on_quit: impl FnOnce() + Send + 'static) {
        let spawned = std::thread::Builder::new().name("asked-to-quit".into()).spawn(move || {
            // SAFETY: the event handle lives as long as `self` ('static).
            if unsafe { WaitForSingleObject(self.quit, INFINITE) } == WAIT_OBJECT_0 {
                on_quit();
            }
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "can't be asked to quit");
        }
    }
}

impl Drop for PrimaryInstance {
    fn drop(&mut self) {
        // SAFETY: we own the handles.
        unsafe {
            let _ = CloseHandle(self.quit);
            let _ = CloseHandle(self.activate);
            let _ = CloseHandle(self.mutex);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_activation_event_leaves_the_folder_free() {
        let dir = tempfile::tempdir().unwrap();
        let event_name = names(dir.path()).activate;
        // SAFETY: a different object type reserves the event name until closed.
        let blocker = unsafe { CreateMutexW(None, false, &event_name) }.unwrap();
        let failed = acquire(dir.path());
        // SAFETY: this test owns the handle.
        unsafe { CloseHandle(blocker) }.unwrap();
        assert!(failed.is_err());
        assert_eq!(is_held(dir.path()), Some(false));
        let held = acquire(dir.path()).unwrap();
        assert_eq!(is_held(dir.path()), Some(true));
        drop(held);
        assert!(matches!(acquire(dir.path()).unwrap(), Instance::Primary(_)));
    }

    #[test]
    fn second_acquire_is_secondary_and_wakes_the_first() {
        let dir = tempfile::tempdir().unwrap();
        let Instance::Primary(primary) = acquire(dir.path()).unwrap() else { panic!("first is primary") };
        assert!(matches!(acquire(dir.path()).unwrap(), Instance::Secondary));
        // SAFETY: as below.
        assert_ne!(unsafe { WaitForSingleObject(primary.activate, 0) }, WAIT_OBJECT_0, "not woken yet");
        wake(dir.path());
        // SAFETY: the handle is owned by `primary`, alive for this call.
        assert_eq!(unsafe { WaitForSingleObject(primary.activate, 0) }, WAIT_OBJECT_0);
        drop(primary);
        assert!(matches!(acquire(dir.path()).unwrap(), Instance::Primary(_)), "free again after exit");
    }

    #[test]
    fn asking_to_quit_reaches_the_copy_and_leaves_no_trace() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("never-made");
        assert!(!ask_to_quit(&missing), "nothing runs");
        let Instance::Primary(primary) = acquire(&missing).unwrap() else { panic!("first is primary") };
        assert!(ask_to_quit(&missing));
        // SAFETY: the handles are owned by `primary`, alive for these calls.
        unsafe {
            assert_eq!(WaitForSingleObject(primary.quit, 0), WAIT_OBJECT_0);
            assert_ne!(WaitForSingleObject(primary.activate, 0), WAIT_OBJECT_0);
        }
        assert!(!missing.exists());
        drop(primary);
        assert!(!ask_to_quit(&missing));
    }

    #[test]
    fn different_data_folders_are_independent() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let first = acquire(a.path()).unwrap();
        assert!(matches!(first, Instance::Primary(_)));
        assert!(matches!(acquire(b.path()).unwrap(), Instance::Primary(_)));
    }
}
