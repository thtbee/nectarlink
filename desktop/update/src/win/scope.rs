// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Whom an installation is for: everyone on the PC, or only the account that installed it (#901).
//!
//! One for everyone is in a folder only administrators can change and keeps its notes under
//! `HKEY_LOCAL_MACHINE`. One for a single account needs no administrator: it's in that account's
//! own `%LOCALAPPDATA%\Programs\Nectarlink`, with its notes under `HKEY_CURRENT_USER`
//! ([`MINE_KEY`]). It has no tasks: the app starts the updater itself, with its own rights.
//!
//! Every program of the account can change that folder and those notes, as it can everything else
//! of the account's. So nothing from there ever gets more rights than the account has: no program
//! in it is started as an administrator, and Windows' own services load nothing from it.

#![allow(unsafe_code)]

use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

use windows::{
    Win32::{
        Foundation::ERROR_SUCCESS,
        System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, HKEY_USERS, RegEnumKeyExW},
    },
    core::PWSTR,
};

use super::{
    current_user_sid,
    permissions::path_is_admin_only,
    registry::{self, KEY},
};

/// The notes about an installation for one account, under its `HKEY_CURRENT_USER`. The app keeps
/// other things in the key above.
pub const MINE_KEY: &str = r"Software\Nectarlink\Installed";
/// Where setup notes the install folder, in either key.
pub const INSTALL_DIR: &str = "InstallDir";
/// The updater's first argument when setup installs for one account: its own folder may not be
/// noted yet, and setup runs a copy from elsewhere.
pub const ONLY_ME_ARG: &str = "--only-me";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Everyone,
    OnlyMe,
}

static SCOPE: OnceLock<Scope> = OnceLock::new();

/// This program works on an installation for one account, whatever folder it's in itself.
pub fn set_only_me() {
    let _ = SCOPE.set(Scope::OnlyMe);
}

/// Whether the installation this program belongs to is only for this account.
pub fn only_me() -> bool {
    *SCOPE.get_or_init(|| install_dir().map_or(Scope::Everyone, |dir| scope_of(&dir))) == Scope::OnlyMe
}

/// The folder this program is installed in: its own, or the one above for the updater.
pub fn install_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let updater = dir.file_name().is_some_and(|name| name.eq_ignore_ascii_case("updater"));
    if updater { dir.parent().map(Path::to_path_buf) } else { Some(dir.to_path_buf()) }
}

/// Whether `program` belongs to a copy that's only this account's: it's never started as an
/// administrator, as other programs of the account can change it ([`super::elevated::start`]).
pub fn never_elevated(program: &Path) -> bool {
    only_me() && install_dir().is_some_and(|dir| is_in(program, &dir))
}

/// Where this account's own installation is, if it has one.
pub fn mine() -> Option<PathBuf> {
    noted(registry::text_in(HKEY_CURRENT_USER, MINE_KEY, INSTALL_DIR))
}

/// Where this account's own copy is, when this program is of another one. The uninstaller of that
/// leaves alone what the app has in Windows for this account: both have it under the same names.
pub fn own_copy_beside() -> Option<PathBuf> {
    beside(&install_dir()?, mine().filter(|mine| mine.join(crate::swap::APP_EXE).is_file()))
}

fn beside(here: &Path, mine: Option<PathBuf>) -> Option<PathBuf> {
    mine.filter(|mine| !same(mine, here))
}

fn noted(dir: Option<String>) -> Option<PathBuf> {
    dir.filter(|dir| !dir.trim().is_empty()).map(PathBuf::from).filter(|dir| dir.is_absolute())
}

fn scope_of(dir: &Path) -> Scope {
    let everyones = noted(registry::text_in(HKEY_LOCAL_MACHINE, KEY, INSTALL_DIR));
    decide(dir, everyones.as_deref(), mine().as_deref(), || path_is_admin_only(dir))
}

/// The account can write down anything about its own installation. That never makes one for
/// everyone its own: neither the one that's noted for everyone, nor any folder that only
/// administrators can change.
fn decide(
    dir: &Path,
    everyones: Option<&Path>,
    mine: Option<&Path>,
    admin_only: impl FnOnce() -> bool,
) -> Scope {
    let is = |other: Option<&Path>| other.is_some_and(|other| same(dir, other));
    if !is(everyones) && is(mine) && !admin_only() { Scope::OnlyMe } else { Scope::Everyone }
}

fn plain(path: &Path) -> String {
    path.to_string_lossy().trim_end_matches('\\').to_lowercase()
}

fn same(a: &Path, b: &Path) -> bool {
    plain(a) == plain(b)
}

/// Whether the program at `path` is in `dir`, or in a folder in it.
pub fn is_in(path: &Path, dir: &Path) -> bool {
    plain(path).starts_with(&format!("{}\\", plain(dir)))
}

/// What the names of the events start with that ask copies to quit (`win/setup_asks.rs` in the
/// app). One account's own copy has names of its own: setup for everyone leaves it alone.
pub fn events() -> String {
    events_for(only_me().then(current_user_sid).flatten().as_deref())
}

fn events_for(sid: Option<&str>) -> String {
    match sid {
        Some(sid) => format!(r"Global\NectarLink.{sid}"),
        None => r"Global\NectarLink".into(),
    }
}

/// The folders of the installations accounts have for themselves, as far as they're signed in: only
/// then can a copy of theirs run. They only say which copies are left alone.
pub fn everybodys_own() -> Vec<PathBuf> {
    let mut found = Vec::new();
    for index in 0.. {
        let mut name = [0u16; 256];
        let mut len = name.len() as u32;
        // SAFETY: a buffer of the length given, which outlives the call.
        let status = unsafe {
            RegEnumKeyExW(HKEY_USERS, index, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None)
        };
        if status != ERROR_SUCCESS {
            break;
        }
        let account = String::from_utf16_lossy(&name[..(len as usize).min(name.len())]);
        found.extend(noted(registry::text_in(HKEY_USERS, &format!(r"{account}\{MINE_KEY}"), INSTALL_DIR)));
    }
    found
}

/// Whether a copy of the app that runs from `path` makes way for files that change in `dir`. `None`:
/// Windows doesn't say where it runs from.
pub fn makes_way(path: Option<&Path>, dir: &Path, only_me: bool, own: &[PathBuf]) -> bool {
    match path {
        Some(path) if is_in(path, dir) => true,
        Some(path) => !only_me && !own.iter().any(|own| is_in(path, own)),
        None => !only_me,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PF: &str = r"C:\Program Files\Nectarlink";
    const MINE: &str = r"C:\Users\me\AppData\Local\Programs\Nectarlink";

    fn scope(dir: &str, everyones: Option<&str>, mine: Option<&str>, admin_only: bool) -> Scope {
        decide(Path::new(dir), everyones.map(Path::new), mine.map(Path::new), || admin_only)
    }

    #[test]
    fn an_installation_belongs_to_whoever_has_it_noted() {
        assert_eq!(scope(MINE, None, Some(MINE), false), Scope::OnlyMe);
        assert_eq!(scope(MINE, Some(PF), Some(&MINE.to_uppercase()), false), Scope::OnlyMe, "both kinds");
        assert_eq!(scope(PF, Some(PF), Some(MINE), true), Scope::Everyone);
        // A build run from its folder, and setup's window.
        assert_eq!(scope(r"C:\src\target\release", Some(PF), Some(MINE), false), Scope::Everyone);
        assert_eq!(scope(MINE, None, None, false), Scope::Everyone);
    }

    #[test]
    fn only_another_copy_is_beside_this_one() {
        let mine = || Some(PathBuf::from(MINE));
        assert_eq!(beside(Path::new(PF), mine()), mine());
        assert_eq!(beside(Path::new(&MINE.to_uppercase()), mine()), None, "it's this one");
        assert_eq!(beside(Path::new(PF), None), None);
    }

    #[test]
    fn an_account_cant_make_the_one_for_everyone_its_own() {
        assert_eq!(scope(PF, Some(PF), Some(PF), true), Scope::Everyone);
        // Cut off on its first install, before setup noted it for everyone.
        assert_eq!(scope(PF, None, Some(PF), true), Scope::Everyone);
        // Somebody chose that very folder for everyone (#102).
        assert_eq!(scope(MINE, Some(MINE), Some(MINE), false), Scope::Everyone);
    }

    /// So the one check for all of it refuses the webcam add-on, phone unlock, and administrator
    /// prompts on a phone there.
    #[test]
    fn what_lies_in_an_accounts_own_folder_is_never_safe() {
        use crate::win::permissions::{exe_is_admin_only, file_is_safe, folder_is_safe};
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
        let dir = tempfile::tempdir_in(local).unwrap();
        for name in ["nectarlink-desktop.exe", "nectarlink_vcam.dll", "nectarlink_credprov.dll"] {
            let file = dir.path().join(name);
            std::fs::write(&file, "x").unwrap();
            assert!(!file_is_safe(&file) && !exe_is_admin_only(&file), "{name}");
        }
        assert!(!folder_is_safe(dir.path()));
        assert!(!path_is_admin_only(dir.path()), "nor the folders above");
    }

    #[test]
    fn only_whole_folder_names_count() {
        let app = |dir: &str| PathBuf::from(format!(r"{dir}\nectarlink-desktop.exe"));
        assert!(is_in(&app(MINE), Path::new(MINE)));
        assert!(is_in(&app(&MINE.to_uppercase()), Path::new(&format!("{MINE}\\"))));
        assert!(!is_in(&app(&format!("{MINE}2")), Path::new(MINE)));
        assert!(!is_in(Path::new(MINE), Path::new(MINE)));
    }

    #[test]
    fn the_two_kinds_leave_each_others_copies_running() {
        let app = |dir: &str| PathBuf::from(format!(r"{dir}\nectarlink-desktop.exe"));
        let own = [PathBuf::from(MINE)];
        let way = |path: &str, dir: &str, only_me| {
            makes_way(Some(app(path).as_path()), Path::new(dir), only_me, &own)
        };
        assert!(way(PF, PF, false));
        assert!(!way(MINE, PF, false), "an account's own copy stays open");
        assert!(way(r"D:\old\Nectarlink", PF, false), "any other goes, as ever");
        assert!(makes_way(None, Path::new(PF), false, &own));
        assert!(way(MINE, MINE, true));
        assert!(!way(PF, MINE, true));
        assert!(!makes_way(None, Path::new(MINE), true, &own));
    }

    #[test]
    fn the_events_of_a_copy_for_everyone_keep_their_names() {
        assert_eq!(events_for(None), r"Global\NectarLink");
        assert_eq!(events_for(Some("S-1-5-21-1-2-3-1001")), r"Global\NectarLink.S-1-5-21-1-2-3-1001");
    }
}
