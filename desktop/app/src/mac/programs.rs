// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The apps this user is running, menu bar apps included.

use std::collections::HashSet;

/// The running apps, each as its bundle (`slack.app`) and as its program
/// inside it (`slack`), in lower case. Another user's don't count. Empty when
/// macOS gives no list.
#[allow(unsafe_code)]
pub fn running() -> HashSet<String> {
    // SAFETY: takes nothing and never fails.
    let own = unsafe { libc::geteuid() };
    // SAFETY: with no buffer it only counts.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let Ok(count) = usize::try_from(count) else { return HashSet::new() };
    // Room for those that start in between.
    let mut pids: Vec<libc::pid_t> = vec![0; count + 64];
    let size = (pids.len() * std::mem::size_of::<libc::pid_t>()) as libc::c_int;
    // SAFETY: the buffer is `size` bytes long.
    let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), size) };
    pids.truncate(usize::try_from(count).unwrap_or(0));
    pids.into_iter()
        .filter(|pid| *pid > 0 && user_of(*pid) == Some(own))
        .filter_map(path_of)
        .filter_map(|path| app_and_program(&path))
        .flat_map(|(app, program)| [app, program])
        .collect()
}

#[allow(unsafe_code)]
fn user_of(pid: libc::pid_t) -> Option<libc::uid_t> {
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdshortinfo>::zeroed();
    let size = std::mem::size_of::<libc::proc_bsdshortinfo>() as libc::c_int;
    // SAFETY: the buffer is the `size` bytes this flavor fills.
    let filled =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDT_SHORTBSDINFO, 0, info.as_mut_ptr().cast(), size) };
    // SAFETY: plain numbers, zeroed above and filled by macOS.
    (filled == size).then(|| unsafe { info.assume_init() }.pbsi_uid)
}

#[allow(unsafe_code)]
fn path_of(pid: libc::pid_t) -> Option<String> {
    let mut buffer = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: writes at most the length passed, and returns how much.
    let len = unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    let len = usize::try_from(len).ok().filter(|len| *len > 0)?;
    Some(String::from_utf8_lossy(buffer.get(..len)?).into_owned())
}

/// The app a program belongs to and the program's name; `None` for one that
/// isn't an app's own. An app's helpers are apps of their own inside it
/// (`Slack Helper.app`), so they aren't taken for it.
fn app_and_program(path: &str) -> Option<(String, String)> {
    let (bundle, program) = path.rsplit_once("/Contents/MacOS/")?;
    let app = bundle.rsplit('/').next()?;
    (app.ends_with(".app") && !program.is_empty()).then(|| (app.to_lowercase(), program.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_can_be_looked_at() {
        let own = std::process::id() as libc::pid_t;
        let exe = std::env::current_exe().unwrap();
        let path = path_of(own).expect("macOS answers for its own process");
        assert_eq!(std::path::Path::new(&path).file_name(), exe.file_name());
        // SAFETY: takes nothing and never fails.
        #[allow(unsafe_code)]
        let user = unsafe { libc::geteuid() };
        assert_eq!(user_of(own), Some(user));
    }

    #[test]
    fn an_app_is_told_from_its_helpers() {
        assert_eq!(
            app_and_program("/Applications/Microsoft Teams.app/Contents/MacOS/MSTeams"),
            Some(("microsoft teams.app".into(), "msteams".into()))
        );
        assert_eq!(
            app_and_program(
                "/Applications/Slack.app/Contents/Frameworks/Slack Helper.app/Contents/MacOS/Slack Helper"
            ),
            Some(("slack helper.app".into(), "slack helper".into()))
        );
        assert_eq!(app_and_program("/usr/bin/line"), None);
        assert_eq!(app_and_program("/Library/Thing.bundle/Contents/MacOS/Thing"), None);
    }
}
