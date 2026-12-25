// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What the packages' launchers put in the environment for this app's own Qt.
//! Programs the app starts must not get it: one built for the system's Qt
//! would load ours with it and crash, as KDE's tools do.

#![allow(unsafe_code)]

use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

const VARIABLES: [&str; 3] = ["LD_LIBRARY_PATH", "QT_PLUGIN_PATH", "QML2_IMPORT_PATH"];

/// The variables as the launcher set them, for [`for_own_program`].
static OURS: OnceLock<Vec<(&'static str, OsString)>> = OnceLock::new();

/// Takes this package's own folders out of the environment, leaving what the
/// user had. The app itself doesn't need them any more: the loader read its
/// variable when the program started, and Qt finds the rest through `qt.conf`.
///
/// # Safety
/// Call it first in `main`, while there is only one thread.
pub unsafe fn take() {
    // Without a Qt of its own (a build on this PC, Nix), nothing here is ours.
    let Some(dir) = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.to_path_buf())) else {
        return;
    };
    if !dir.join("qt.conf").is_file() {
        return;
    }
    let ours = own_folders(&dir);
    let mut taken = Vec::new();
    for name in VARIABLES {
        let Some(value) = std::env::var_os(name) else { continue };
        let Some(left) = without(&value, &ours) else { continue };
        // SAFETY: no other thread runs yet (this function's contract).
        unsafe {
            match left {
                Some(left) => std::env::set_var(name, left),
                None => std::env::remove_var(name),
            }
        }
        taken.push((name, value));
    }
    let _ = OURS.set(taken);
}

/// Gives `command`, which starts this app's own program, what the launcher
/// would.
pub fn for_own_program(command: &mut Command) -> &mut Command {
    let ours = OURS.get().map(Vec::as_slice).unwrap_or_default();
    command.envs(ours.iter().map(|(name, value)| (name, value)))
}

/// Where the packages put Qt: beside the program (.deb, .rpm, tarball) or
/// beside its `bin` folder (AppImage).
fn own_folders(dir: &Path) -> Vec<PathBuf> {
    [Some(dir), dir.parent()]
        .into_iter()
        .flatten()
        .flat_map(|base| ["lib", "plugins", "qml"].map(|name| resolved(&base.join(name))))
        .collect()
}

fn resolved(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// The path list `value` without the folders in `ours`: `None` when it has
/// none of them, `Some(None)` when nothing else is left.
fn without(value: &OsStr, ours: &[PathBuf]) -> Option<Option<OsString>> {
    let all: Vec<PathBuf> = std::env::split_paths(value).collect();
    let left: Vec<&PathBuf> =
        all.iter().filter(|p| p.as_os_str().is_empty() || !ours.contains(&resolved(p))).collect();
    if left.len() == all.len() {
        return None;
    }
    Some(if left.is_empty() { None } else { std::env::join_paths(left).ok() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_packages_folders_leave_the_environment() {
        let ours = own_folders(Path::new("/usr/lib/nectarlink"));
        let left = |value: &str| without(OsStr::new(value), &ours);
        assert_eq!(left("/usr/lib/nectarlink/lib"), Some(None));
        assert_eq!(left("/usr/lib/nectarlink/plugins:/home/me/qt"), Some(Some("/home/me/qt".into())));
        // Nothing of ours in it: left exactly as it is.
        assert_eq!(left("/home/me/lib:/opt/qt/lib"), None);
        assert_eq!(left(""), None);

        let ours = own_folders(Path::new("/tmp/.mount_Nectar/usr/bin"));
        assert_eq!(without(OsStr::new("/tmp/.mount_Nectar/usr/qml"), &ours), Some(None));
    }

    #[test]
    fn a_folder_reached_through_a_link_is_still_ours() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        std::fs::create_dir_all(real.join("lib")).unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let value = link.join("lib").into_os_string();
        assert_eq!(without(&value, &own_folders(&real)), Some(None));
    }
}
