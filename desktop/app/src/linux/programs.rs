// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The programs this user is running, from `/proc`. Programs in a Flatpak, a
//! Snap or an AppImage are there too, under the same names.

use std::{collections::HashSet, fs, path::Path};

/// The kernel keeps this much of a process's name.
const NAME_LEN: usize = 15;

/// The file names of the running programs (`signal-desktop`), in lower case.
/// Another user's don't count. Empty when `/proc` can't be read.
#[allow(unsafe_code)]
pub fn running() -> HashSet<String> {
    // SAFETY: takes nothing and never fails.
    let own = unsafe { libc::geteuid() };
    let Ok(processes) = fs::read_dir("/proc") else { return HashSet::new() };
    processes
        .flatten()
        .filter(|p| p.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
        .filter_map(|p| {
            // The owner of the folder can be root for a process that keeps
            // itself private; this always tells.
            let status = fs::read_to_string(p.path().join("status")).ok()?;
            let (name, user) = name_and_user(&status)?;
            if user != own {
                return None;
            }
            let exe = fs::read_link(p.path().join("exe")).ok();
            Some(program(name, exe.as_deref()))
        })
        .filter(|name| !name.is_empty())
        .collect()
}

/// A process's name and effective user, from its `status`.
fn name_and_user(status: &str) -> Option<(&str, u32)> {
    let field = |key: &str| status.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':'));
    let user = field("Uid")?.split_whitespace().nth(1)?.parse().ok()?;
    Some((field("Name")?.trim(), user))
}

/// What a process runs: its program's file name, or the name it goes by when
/// the file can't be looked up. That name can be cut short, so it counts only
/// when it's whole.
fn program(name: &str, exe: Option<&Path>) -> String {
    let file = exe.and_then(Path::file_name).map(|f| f.to_string_lossy());
    match file {
        // An app that updated itself still runs from the file it replaced.
        Some(file) => file.strip_suffix(" (deleted)").unwrap_or(&file).to_lowercase(),
        None if name.len() < NAME_LEN => name.to_lowercase(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_program_is_running() {
        let own = std::env::current_exe().unwrap();
        let own = own.file_name().unwrap().to_string_lossy().to_lowercase();
        assert!(running().contains(&own), "{own}");
    }

    #[test]
    fn a_process_is_known_by_its_program() {
        let status =
            "Name:\tsignal-desktop\nUmask:\t0022\nState:\tS (sleeping)\nUid:\t1000\t1001\t1000\t1000\n";
        assert_eq!(name_and_user(status), Some(("signal-desktop", 1001)));
        assert_eq!(name_and_user("Name:\tx\n"), None);

        let at = |path: &'static str| Some(Path::new(path));
        assert_eq!(program("MainThread", at("/opt/Signal/signal-desktop")), "signal-desktop");
        assert_eq!(program("Telegram", at("/home/a/Telegram/Telegram (deleted)")), "telegram");
        assert_eq!(program("Discord", None), "discord");
        assert_eq!(program("telegram-deskto", None), "", "cut short: it could be another program");
    }
}
