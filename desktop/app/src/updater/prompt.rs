// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Once the new version may be installed: how long until setup has asked this copy to quit, at
/// the latest.
#[cfg(windows)]
const INSTALLER_CLOSES_WITHIN: Duration = Duration::from_secs(3 * 60);

/// The installer with Windows' administrator prompt (no update task). The
/// prompt is for the updater, not the download: a file
/// in a folder this account can change could be swapped between being
/// checked and being run, so it's checked and run only once elevated, from
/// a copy only administrators can change. The download staged here is
/// reused when it matches. As with the task, the new version is tried first,
/// and a failure is said here.
///
/// The installer then asks this copy to quit (`make_way`), and what's started
/// here opens the new version: the installer may run in the administrator's
/// account, and doesn't know this one.
#[cfg(windows)]
pub(super) fn install_with_prompt(update: &Update, _staged: &Path) -> Result<(), String> {
    use crate::platform::elevated;
    let failed = |e: String| {
        tracing::warn!(error = e, "update failed");
        result::count(Outcome::NotStarted);
        tr!("Updater", "The update couldn't be started. Try again.")
    };
    let exe = match working_updater() {
        Ok(exe) => exe,
        // A virus scanner may have removed or blocked it. Setup brings it back.
        Err(e) => {
            tracing::warn!(error = e, "nothing can install the update; opening the download page");
            result::count(Outcome::NotStarted);
            let _ = crate::platform::shell::open_url(&update.notes_url);
            return Err(tr!(
                "Updater",
                "NectarLink's updater is missing. Install the new version from the download page."
            ));
        }
    };
    let before = result::last_so_far();
    let arguments = format!("{} {}", nectarlink_update::service::ELEVATED_ARG, channel().as_str());
    let process = match elevated::start(&exe, &arguments) {
        Ok(process) => process,
        Err(elevated::Error::Declined) => {
            // The user's own choice: not a failure to count.
            tracing::info!("the administrator prompt was declined");
            return Err(tr!("Updater", "The update couldn't be started. Try again."));
        }
        Err(elevated::Error::Other(e)) => return Err(failed(e)),
    };
    let ready = match trial::wait_and_try(before.as_ref(), || process.exit_code().is_some()) {
        Ok(ready) => ready,
        Err(outcome) => {
            tracing::warn!(?outcome, "the elevated update didn't install");
            result::count(outcome);
            return Err(stopped_text(result::stopped(outcome)));
        }
    };
    let opener = match hand_over(ready.as_deref(), true) {
        Ok(opener) => opener,
        Err(NotInstalled::Update(outcome)) => {
            result::count(outcome);
            return Err(stopped_text(result::stopped(outcome)));
        }
        Err(e) => return Err(failed(format!("{e:?}"))),
    };
    // Setup closes this copy, which ends this wait too.
    std::thread::spawn(move || {
        process.wait(INSTALLER_CLOSES_WITHIN);
        opener.cancel();
        let outcome = result::last().map_or(Outcome::Other, |last| last.outcome);
        tracing::warn!(?outcome, "the installer stopped before it closed this copy");
        result::count(outcome);
        crate::bridge::updater::installer_stopped(stopped_text(result::stopped(outcome)));
    });
    Ok(())
}

/// Root-executed shell script that copies a user-staged `.deb` into a
/// root-owned `0700` directory (`/var/cache/nectarlink-update`), verifies its
/// SHA-256 digest as root on the root-owned copy, and only then runs
/// `dpkg -i`. Prevents TOCTOU replacement in the user-writable cache directory.
#[cfg(target_os = "linux")]
pub(super) const PRIVILEGED_DEB_INSTALL_SCRIPT: &str = "\
dir=\"/var/cache/nectarlink-update\"\n\
rm -rf -- \"$dir\"\n\
install -d -m 0700 -o 0 -g 0 \"$dir\"\n\
trap 'rm -rf -- \"$dir\"' EXIT\n\
dst=\"$dir/nectarlink-update.deb\"\n\
install -m 0600 -o 0 -g 0 \"$1\" \"$dst\"\n\
printf '%s  %s\\n' \"$2\" \"$dst\" | sha256sum -c --status -\n\
apt-get install -y -- \"$dst\" || dpkg -i -- \"$dst\"\n";

/// Installs the RPM in `$1` with whichever package manager the system has.
/// Its SHA-256 is checked before this runs; release RPMs aren't GPG-signed.
#[cfg(target_os = "linux")]
macro_rules! rpm_install_command {
    () => {
        "\
if command -v dnf >/dev/null 2>&1; then dnf install -y --nogpgcheck -- \"$1\"; \
elif command -v zypper >/dev/null 2>&1; then zypper --non-interactive install --allow-unsigned-rpm -- \"$1\"; \
else rpm -U --replacepkgs -- \"$1\"; fi"
    };
}

#[cfg(all(test, target_os = "linux"))]
pub(super) const RPM_INSTALL_COMMAND: &str = rpm_install_command!();

/// The `.rpm` counterpart of [`PRIVILEGED_DEB_INSTALL_SCRIPT`].
#[cfg(target_os = "linux")]
pub(super) const PRIVILEGED_RPM_INSTALL_SCRIPT: &str = concat!(
    "\
dir=\"/var/cache/nectarlink-update\"\n\
rm -rf -- \"$dir\"\n\
install -d -m 0700 -o 0 -g 0 \"$dir\"\n\
trap 'rm -rf -- \"$dir\"' EXIT\n\
dst=\"$dir/nectarlink-update.rpm\"\n\
install -m 0600 -o 0 -g 0 \"$1\" \"$dst\"\n\
printf '%s  %s\\n' \"$2\" \"$dst\" | sha256sum -c --status -\n\
set -- \"$dst\"\n",
    rpm_install_command!(),
    "\n"
);

#[cfg(target_os = "linux")]
const PRIVILEGED_TAR_INSTALL_SCRIPT: &str = "\
dir=\"/var/cache/nectarlink-update\"\n\
rm -rf -- \"$dir\"\n\
install -d -m 0700 -o 0 -g 0 \"$dir\"\n\
trap 'rm -rf -- \"$dir\"' EXIT\n\
dst=\"$dir/nectarlink-update.tar.gz\"\n\
install -m 0600 -o 0 -g 0 \"$1\" \"$dst\"\n\
printf '%s  %s\\n' \"$2\" \"$dst\" | sha256sum -c --status -\n\
tar -C \"$dir\" -xzf \"$dst\"\n\
set -- \"$dir\"/Nectarlink-*/install.sh\n\
[ -x \"$1\" ] && \"$1\"\n";

/// The path this app was started from, to start the new version from after a
/// package update. Linux adds " (deleted)" once the file there was replaced (by
/// an earlier update while this kept running); the path itself is still right.
#[cfg(target_os = "linux")]
pub(crate) fn installed_exe() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(strip_deleted(exe))
}

#[cfg(target_os = "linux")]
pub(super) fn strip_deleted(exe: std::path::PathBuf) -> std::path::PathBuf {
    use std::os::unix::ffi::OsStrExt;
    let bytes = exe.as_os_str().as_bytes();
    match bytes.strip_suffix(b" (deleted)") {
        Some(path) => std::path::PathBuf::from(std::ffi::OsStr::from_bytes(path)),
        None => exe,
    }
}

/// Starts the new version once this one has quit. If that can't be arranged
/// the app stays open (it would otherwise just disappear) and says the update
/// is in place.
#[cfg(target_os = "linux")]
fn relaunch_after_install(exe: &Path, version: &str) -> Result<(), String> {
    spawn_relauncher(exe, version, true).map_err(|e| {
        tracing::warn!(error = e, "installed, but can't start the new version");
        tr!("Updater", "The update is installed. Restart NectarLink to use it.")
    })
}

#[cfg(target_os = "linux")]
pub(super) fn install_with_prompt(update: &Update, staged: &Path) -> Result<(), String> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

    let failed = |e: String| {
        tracing::warn!(error = e, "update failed");
        result::count(Outcome::Other);
        tr!("Updater", "The update couldn't be started. Try again.")
    };
    let expected = update.sha256.clone();
    if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(StageError::Damaged.for_user());
    }
    if sha256_file(staged).map_err(|e| failed(e.to_string()))? != expected {
        let _ = std::fs::remove_file(staged);
        return Err(StageError::Damaged.for_user());
    }

    let staged_name = staged.file_name().and_then(|s| s.to_str()).unwrap_or_default();
    if let Some(appimage_path) = crate::platform::appimage::own()
        && staged_name.ends_with(".AppImage")
    {
        let new_path = appimage_path.with_extension("AppImage.new");
        let replaced = std::fs::copy(staged, &new_path)
            .and_then(|_| std::fs::set_permissions(&new_path, std::fs::Permissions::from_mode(0o755)))
            // On disk before it takes the old one's place, or a power cut could leave an empty program.
            .and_then(|()| std::fs::File::open(&new_path)?.sync_all())
            .and_then(|()| std::fs::rename(&new_path, &appimage_path));
        if let Err(e) = replaced {
            let _ = std::fs::remove_file(&new_path);
            return Err(failed(e.to_string()));
        }
        spawn_relauncher(&appimage_path, &update.version, true)?;
        quit_for_update();
        return Ok(());
    }

    if staged_name.ends_with(".deb") {
        let staged_str = staged.to_string_lossy();
        // Before installing: once the package replaces the binary, Linux names
        // the running one "<path> (deleted)", which can't be started.
        let exe = installed_exe();
        let code = crate::platform::elevated::run_elevated(
            Path::new("sh"),
            &["-e", "-c", PRIVILEGED_DEB_INSTALL_SCRIPT, "sh", &staged_str, &expected],
        )
        .map_err(failed)?;
        if code != 0 {
            return Err(failed(format!("privileged .deb install exited with status {code}")));
        }
        if let Some(exe) = exe {
            relaunch_after_install(&exe, &update.version)?;
        }
        quit_for_update();
        return Ok(());
    }

    if staged_name.ends_with(".rpm") {
        let staged_str = staged.to_string_lossy();
        // Before installing: once the package replaces the binary, Linux names
        // the running one "<path> (deleted)", which can't be started.
        let exe = installed_exe();
        let code = crate::platform::elevated::run_elevated(
            Path::new("sh"),
            &["-e", "-c", PRIVILEGED_RPM_INSTALL_SCRIPT, "sh", &staged_str, &expected],
        )
        .map_err(failed)?;
        if code != 0 {
            return Err(failed(format!("privileged .rpm install exited with status {code}")));
        }
        if let Some(exe) = exe {
            relaunch_after_install(&exe, &update.version)?;
        }
        quit_for_update();
        return Ok(());
    }

    if staged_name.ends_with(".tar.gz") {
        let exe = installed_exe();
        let resolved_exe = exe.as_ref().map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()));
        let needs_root =
            resolved_exe.as_ref().is_some_and(|p| p.starts_with("/opt/") || p.starts_with("/usr/"));

        if needs_root {
            let staged_str = staged.to_string_lossy();
            let code = crate::platform::elevated::run_elevated(
                Path::new("sh"),
                &["-e", "-c", PRIVILEGED_TAR_INSTALL_SCRIPT, "sh", &staged_str, &expected],
            )
            .map_err(failed)?;
            if code != 0 {
                return Err(failed(format!("privileged .tar.gz install exited with status {code}")));
            }
        } else {
            let extract_dir = prepare_unix_staging_dir()
                .map_err(|e| failed(e.to_string()))?
                .join(format!("extract-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&extract_dir);
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&extract_dir)
                .map_err(|e| failed(e.to_string()))?;
            let status = std::process::Command::new("sh")
                .args([
                    "-e",
                    "-c",
                    "tar -C \"$2\" -xzf \"$1\" && set -- \"$2\"/Nectarlink-*/install.sh && [ -x \"$1\" ] && \"$1\"",
                    "sh",
                ])
                .arg(staged)
                .arg(&extract_dir)
                .stdin(std::process::Stdio::null())
                .status()
                .map_err(|e| failed(e.to_string()))?;
            let _ = std::fs::remove_dir_all(&extract_dir);
            if !status.success() {
                return Err(failed(format!("user .tar.gz install exited with status {status}")));
            }
        }
        if let Some(exe) = exe {
            relaunch_after_install(&exe, &update.version)?;
        }
        quit_for_update();
        return Ok(());
    }

    if crate::platform::shell::open_url(&update.notes_url).is_err() {
        return Err(tr!("Updater", "The update couldn't be started. Try again."));
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux")))]
pub(super) fn install_with_prompt(_update: &Update, _staged: &Path) -> Result<(), String> {
    Err("Updates are not supported on this platform.".into())
}
