// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Debug builds only: loads the app's QML from a folder instead of the
//! compiled module, so a QML edit needs a relaunch of the same executable,
//! not a build (`--qml-from <dir>`, or `NECTARLINK_QML_FROM`; see
//! docs/technical/building-and-testing.md). Off unless asked for, so a normal
//! debug run still tests the compiled QML. The C++ half is `dev_qml_install`
//! in `cpp/app_helpers.cpp`. None of this is in a release build.

use std::{
    path::{Path, PathBuf},
    pin::Pin,
    sync::OnceLock,
};

use cxx_qt_lib::QQmlApplicationEngine;

/// `--qml-from <dir>`, also accepted as `--qml-from=<dir>`.
pub(crate) const ARG: &str = "--qml-from";
/// The same as an environment variable. The flag wins.
const ENV: &str = "NECTARLINK_QML_FROM";

/// The folder, once [`init`] has checked it.
static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Takes the folder from `--qml-from` (`arg`) or the environment and checks
/// it. If there is one, also stops Qt writing compiled QML to its disk
/// cache, which would be in the installed app's folder. Called at the top
/// of `main`, before Qt or any other thread starts.
pub(crate) fn init(arg: Option<&Path>) -> Result<(), String> {
    let asked = match arg {
        Some(arg) => arg.to_path_buf(),
        None => match std::env::var_os(ENV).filter(|dir| !dir.is_empty()) {
            Some(dir) => PathBuf::from(dir),
            None => return Ok(()),
        },
    };
    let dir = checked(&asked)?;
    disable_qml_disk_cache();
    eprintln!("nectarlink: loading QML from {} (debug build)", dir.display());
    let _ = FOLDER.set(dir);
    Ok(())
}

/// Makes `engine` load from the folder, if [`init`] was given one; else does
/// nothing. Before the engine's first load. `gen_dir` gets the module's
/// qmldir. Ends the process if the folder can't be used.
pub(crate) fn install(engine: Pin<&mut QQmlApplicationEngine>, gen_dir: &Path) {
    let Some(dir) = FOLDER.get() else { return };
    // `checked` made sure the folder's path is UTF-8.
    let dir = dir.to_str().unwrap_or_default();
    if !crate::bridge::native::ffi::dev_qml_install(engine, dir, &gen_dir.to_string_lossy()) {
        eprintln!("nectarlink: {ARG}: can't load QML from {dir}; see the QML warning above or in qml.log");
        std::process::exit(1);
    }
}

/// QML from the folder changes between runs, and Qt's cache of compiled
/// QML is in the app's data location, which can be the installed app's.
#[allow(unsafe_code)]
fn disable_qml_disk_cache() {
    // SAFETY: only from `init`, which `main` calls before it starts any
    // thread or Qt, so nothing reads or writes the environment meanwhile.
    unsafe { std::env::set_var("QML_DISABLE_DISK_CACHE", "1") };
}

/// The canonical folder, if it has an `App.qml` and a UTF-8 path.
fn checked(asked: &Path) -> Result<PathBuf, String> {
    let fail = |why: &str| {
        Err(format!(
            "{ARG} {}: {why}. Point it at desktop/app/qml, or a copy of it, \
             with `{ARG} <dir>` or {ENV}=<dir>.",
            asked.display()
        ))
    };
    let dir = match std::fs::canonicalize(asked) {
        Ok(dir) => without_verbatim_prefix(dir),
        Err(e) => return fail(&e.to_string()),
    };
    if !dir.is_dir() {
        return fail("not a folder");
    }
    if !dir.join("App.qml").is_file() {
        return fail("no App.qml in it");
    }
    if dir.to_str().is_none() {
        return fail("the path isn't UTF-8");
    }
    Ok(dir)
}

/// `canonicalize` gives `\\?\C:\...` on Windows, which Qt doesn't take as a
/// local path. A drive path is the same without it.
fn without_verbatim_prefix(path: PathBuf) -> PathBuf {
    if let Some(rest) = path.to_str().and_then(|p| p.strip_prefix(r"\\?\"))
        && rest.as_bytes().get(1) == Some(&b':')
    {
        return PathBuf::from(rest);
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_with_app_qml_is_taken_canonical() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("App.qml"), "import QtQuick\nItem {}\n").unwrap();
        std::fs::create_dir(dir.path().join("pages")).unwrap();
        let roundabout = dir.path().join("pages").join("..");
        let got = checked(&roundabout).unwrap();
        assert!(got.join("App.qml").is_file());
        assert!(!got.to_string_lossy().contains(".."), "{}", got.display());
        assert!(!got.to_string_lossy().starts_with(r"\\?\"), "{}", got.display());
        assert_eq!(got, without_verbatim_prefix(std::fs::canonicalize(dir.path()).unwrap()));
    }

    #[test]
    fn a_folder_without_app_qml_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Main.qml"), "").unwrap();
        let err = checked(dir.path()).unwrap_err();
        assert!(err.contains("no App.qml"), "{err}");
        assert!(err.contains(ENV), "{err}");
    }

    #[test]
    fn a_missing_folder_or_a_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert!(checked(&dir.path().join("nowhere")).is_err());
        let file = dir.path().join("App.qml");
        std::fs::write(&file, "").unwrap();
        assert!(checked(&file).unwrap_err().contains("not a folder"));
    }

    #[test]
    fn only_a_drive_path_loses_the_verbatim_prefix() {
        assert_eq!(without_verbatim_prefix(PathBuf::from(r"\\?\C:\src\qml")), PathBuf::from(r"C:\src\qml"));
        assert_eq!(
            without_verbatim_prefix(PathBuf::from(r"\\?\UNC\host\share\qml")),
            PathBuf::from(r"\\?\UNC\host\share\qml")
        );
        assert_eq!(without_verbatim_prefix(PathBuf::from("/home/me/qml")), PathBuf::from("/home/me/qml"));
    }
}
