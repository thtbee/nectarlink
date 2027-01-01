// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Setup asks every running copy, in every signed-in account, to make way.
//!
//! Setup runs with administrator rights, so it writes nothing into a user's
//! folder and can't know which data folders are in use. Each copy waits on a
//! pair of events of its own instead, `Global\NectarLink.Update.<n>` and
//! `Global\NectarLink.Quit.<n>`, with the first number that's free, and setup
//! (`nectarlink.nsi`, `SignalCopies`) sets those of all numbers. Only SYSTEM
//! and administrators may open them. One whose name somebody else took is
//! never used: the copy takes the next number.
//!
//! A copy that's installed for one account only (#901) uses names of its own
//! (`scope::events`), which that account's setup and updater may open too. Setup
//! for everyone leaves it running.
//!
//! The other way round, a copy has an update wait that nobody asked for, by an
//! event that's only there while somebody uses the PC again ([`hold_update`]).
//! The update task looks for it right before it starts setup.

#![allow(unsafe_code)]

use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HLOCAL, LocalFree, WAIT_OBJECT_0,
        },
        Security::{
            Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
            PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
        },
        System::Threading::{CreateEventW, INFINITE, WaitForMultipleObjects},
    },
    core::HSTRING,
};

use nectarlink_update::win::{current_user_sid, hold, scope};

/// How many copies setup can ask; `nectarlink.nsi` has the same number.
const NUMBERS: u32 = 32;
/// SYSTEM and administrators may set it, nobody else may open it.
const SDDL: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)";

/// [`SDDL`], and with `sid` that account as well.
fn sddl(sid: Option<&str>) -> String {
    sid.map_or_else(|| SDDL.into(), |sid| format!("{SDDL}(A;;GA;;;{sid})"))
}

/// What setup wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// Quit, and come back once the new version is there.
    Update,
    /// Quit: NectarLink is being removed.
    Quit,
}

struct Events {
    update: HANDLE,
    quit: HANDLE,
}

// SAFETY: kernel handles are usable from any thread.
unsafe impl Send for Events {}

impl Drop for Events {
    fn drop(&mut self) {
        // SAFETY: we own both handles.
        unsafe {
            let _ = CloseHandle(self.update);
            let _ = CloseHandle(self.quit);
        }
    }
}

/// A new event by this name, or `None` when there's one already (or one this
/// account may not open).
fn new_event(name: &str) -> Option<HANDLE> {
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: a valid string and out pointer; `descriptor` is freed below.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &HSTRING::from(sddl(scope::only_me().then(current_user_sid).flatten().as_deref())),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
    }
    .ok()?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    let name = HSTRING::from(name);
    // Auto-reset. SAFETY: the attributes and the name outlive the call.
    let event = unsafe { CreateEventW(Some(&attributes), false, false, &name) };
    // SAFETY: read right after the call it belongs to.
    let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
    unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    let event = event.ok()?;
    if existed {
        // SAFETY: opened above.
        let _ = unsafe { CloseHandle(event) };
        return None;
    }
    Some(event)
}

/// The update task starts no setup while this is there. It goes with this process.
#[derive(Debug)]
pub struct Hold(HANDLE);

impl Drop for Hold {
    fn drop(&mut self) {
        // SAFETY: we own the handle.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Has the update task wait, `None` when another copy has it wait already. Any
/// account may: it could turn automatic updates off for the PC just as well.
pub fn hold_update() -> Option<Hold> {
    new_event(&hold::name()).map(Hold)
}

fn events(prefix: &str) -> Option<Events> {
    (0..NUMBERS).find_map(|n| {
        let update = new_event(&format!("{prefix}.Update.{n}"))?;
        let Some(quit) = new_event(&format!("{prefix}.Quit.{n}")) else {
            // SAFETY: made above.
            let _ = unsafe { CloseHandle(update) };
            return None;
        };
        Some(Events { update, quit })
    })
}

/// Which of the two is set first. `None` when Windows can't wait on them.
fn wait(events: &Events, millis: u32) -> Option<Asked> {
    // SAFETY: both handles live as long as `events`.
    let woke = unsafe { WaitForMultipleObjects(&[events.quit, events.update], false, millis) };
    if woke == WAIT_OBJECT_0 {
        Some(Asked::Quit)
    } else if woke.0 == WAIT_OBJECT_0.0 + 1 {
        Some(Asked::Update)
    } else {
        None
    }
}

/// Calls `make_way` (on a thread of its own) once setup asks.
pub fn watch(make_way: impl FnOnce(Asked) + Send + 'static) {
    let Some(events) = events(&scope::events()) else {
        tracing::warn!("setup can't ask this copy to quit");
        return;
    };
    let spawned = std::thread::Builder::new().name("setup-asks".into()).spawn(move || {
        if let Some(asked) = wait(&events, INFINITE) {
            tracing::info!(?asked, "setup asks this copy to make way");
            make_way(asked);
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "setup can't ask this copy to quit");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nectarlink_update::win::hold::is_there;
    use windows::Win32::System::Threading::SetEvent;

    /// Not the real names, which would ask the copies running on this PC.
    fn prefix(name: &str) -> String {
        format!(r"Local\NectarLink.Test.{name}.{}", std::process::id())
    }

    #[test]
    fn only_a_copy_of_its_own_lets_its_account_ask() {
        assert_eq!(sddl(None), "D:P(A;;GA;;;SY)(A;;GA;;;BA)");
        assert_eq!(sddl(Some("S-1-5-21-7")), "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;S-1-5-21-7)");
    }

    #[test]
    fn each_copy_has_its_own_events() {
        let prefix = prefix("own");
        let first = events(&prefix).unwrap();
        let second = events(&prefix).unwrap();
        // SAFETY: a handle this test owns.
        unsafe { SetEvent(second.update) }.unwrap();
        assert_eq!(wait(&first, 0), None);
        assert_eq!(wait(&second, 0), Some(Asked::Update));
        assert_eq!(wait(&second, 0), None, "asked once");
        // SAFETY: as above.
        unsafe { SetEvent(first.quit) }.unwrap();
        assert_eq!(wait(&first, 0), Some(Asked::Quit));
    }

    #[test]
    fn an_update_waits_only_as_long_as_somebody_holds_it() {
        // As the update task opens it, but by its own maker, who may too.
        let name = format!("{}.UpdateWaits", prefix("hold"));
        assert!(!is_there(&name));
        // SAFETY: a valid name. With the maker's own rights, as this test isn't SYSTEM.
        let hold = Hold(unsafe { CreateEventW(None, false, false, &HSTRING::from(name.as_str())) }.unwrap());
        assert!(is_there(&name));
        assert!(new_event(&name).is_none(), "one is enough");
        drop(hold);
        assert!(!is_there(&name));
    }

    #[test]
    fn an_event_somebody_else_made_is_never_used() {
        let prefix = prefix("taken");
        let taken = new_event(&format!("{prefix}.Quit.0")).unwrap();
        let ours = events(&prefix).unwrap();
        // SAFETY: a handle this test owns.
        unsafe { SetEvent(taken) }.unwrap();
        assert_eq!(wait(&ours, 0), None);
        // SAFETY: as above.
        unsafe { CloseHandle(taken) }.unwrap();
        // The first number is free again, the second is ours.
        assert!(new_event(&format!("{prefix}.Update.0")).is_some());
        assert!(new_event(&format!("{prefix}.Update.1")).is_none());
    }
}
