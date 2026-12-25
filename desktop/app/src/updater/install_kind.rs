// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Whether `path` is a link or a junction (a reparse point Windows follows).
pub(super) fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

/// Whether `name` in the staging folder is an installer of ours (or one being
/// downloaded), the only files staging clears.
pub(super) fn is_old_installer(name: &str) -> bool {
    let name = name.strip_suffix(".part").unwrap_or(name);
    [".exe", ".msi", ".deb", ".rpm", ".AppImage", ".dmg", ".tar.gz", ".zip"]
        .iter()
        .any(|suffix| is_installer_name(name, suffix))
}

/// Whether `name` is one of our files ending in `suffix`. The name becomes
/// a file name under %TEMP%: a plain name only, never a path.
pub(super) fn is_installer_name(name: &str, suffix: &str) -> bool {
    name.ends_with(suffix)
        && (name.starts_with("Nectarlink-")
            || name.starts_with("nectarlink_")
            || name.starts_with("nectarlink-"))
        && feed::is_plain_name(name)
}

/// The files this install takes, best first.
#[cfg(windows)]
pub(super) fn install_suffixes() -> &'static [&'static str] {
    std::slice::from_ref(&INSTALLER_SUFFIX)
}

#[cfg(target_os = "linux")]
pub(super) fn install_suffixes() -> &'static [&'static str] {
    linux_suffixes(linux_install_kind())
}

#[cfg(not(any(windows, target_os = "linux")))]
pub(super) fn install_suffixes() -> &'static [&'static str] {
    &[]
}

#[cfg(windows)]
const INSTALLER_SUFFIX: &str =
    if cfg!(target_arch = "aarch64") { "-arm64-setup.exe" } else { "-x64-setup.exe" };

// Each kind of install only takes its own kind of file: a .deb installed
// under a running AppImage, say, leaves the AppImage as old as it was (and
// the update is offered again), and a tarball beside a package is a second
// copy in /opt.
#[cfg(target_os = "linux")]
const APPIMAGE_SUFFIXES: &[&str] =
    if cfg!(target_arch = "aarch64") { &["-aarch64.AppImage"] } else { &["-x86_64.AppImage"] };

#[cfg(target_os = "linux")]
const DEB_SUFFIXES: &[&str] = if cfg!(target_arch = "aarch64") { &["_arm64.deb"] } else { &["_amd64.deb"] };

#[cfg(target_os = "linux")]
const TARBALL_SUFFIXES: &[&str] =
    if cfg!(target_arch = "aarch64") { &["-linux-aarch64.tar.gz"] } else { &["-linux-x86_64.tar.gz"] };

#[cfg(target_os = "linux")]
const RPM_SUFFIXES: &[&str] =
    if cfg!(target_arch = "aarch64") { &[".aarch64.rpm"] } else { &[".x86_64.rpm"] };

#[cfg(any(target_os = "linux", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LinuxInstallKind {
    AppImage,
    Deb,
    Rpm,
    Tarball,
    /// Owned by a package manager we don't build packages for (AUR/pacman,
    /// Nix, Flatpak, or another distro package under `/usr`). Installing a
    /// tarball beside it would drop a second copy in `/opt/nectarlink` and
    /// relaunch the old binary.
    ExternallyManaged,
}

#[cfg(any(target_os = "linux", test))]
pub(super) fn classify_linux_install(
    has_appimage: bool,
    resolved_exe: Option<&str>,
    has_dpkg: bool,
    has_rpm: bool,
    pacman_owned: bool,
    is_flatpak: bool,
) -> LinuxInstallKind {
    if has_appimage {
        return LinuxInstallKind::AppImage;
    }
    if is_flatpak || pacman_owned {
        return LinuxInstallKind::ExternallyManaged;
    }
    if let Some(path) = resolved_exe {
        if path.starts_with("/nix/store/") {
            return LinuxInstallKind::ExternallyManaged;
        }
        if path.starts_with("/opt/nectarlink")
            || Path::new(path).parent().and_then(|p| p.file_name()).is_some_and(|n| n == "nectarlink-app")
        {
            return LinuxInstallKind::Tarball;
        }
    }
    if has_dpkg {
        return LinuxInstallKind::Deb;
    }
    if has_rpm {
        return LinuxInstallKind::Rpm;
    }
    if let Some(path) = resolved_exe
        && path.starts_with("/usr/")
        && !path.starts_with("/usr/local/")
    {
        return LinuxInstallKind::ExternallyManaged;
    }
    // No package owns this copy: it came from the tarball, wherever it was unpacked.
    LinuxInstallKind::Tarball
}

/// A value found once, the first time it's asked for, and read without
/// waiting from then on.
#[cfg(any(target_os = "linux", test))]
pub(super) struct FoundOnce<T> {
    cell: std::sync::OnceLock<T>,
}

#[cfg(any(target_os = "linux", test))]
impl<T: Copy> FoundOnce<T> {
    pub(super) const fn new() -> Self {
        Self { cell: std::sync::OnceLock::new() }
    }

    /// The value, found with `find` on the first call. Calls made while it's
    /// being found wait for that one search instead of starting their own.
    pub(super) fn get_or_find(&self, find: impl FnOnce() -> T) -> T {
        *self.cell.get_or_init(find)
    }

    /// The value if it has been found, without waiting.
    pub(super) fn known(&self) -> Option<T> {
        self.cell.get().copied()
    }
}

/// How this copy was installed, found once: the package manager queries
/// behind it don't change while the app runs.
#[cfg(target_os = "linux")]
pub(super) static LINUX_INSTALL_KIND: FoundOnce<LinuxInstallKind> = FoundOnce::new();

#[cfg(target_os = "linux")]
pub(super) fn linux_install_kind() -> LinuxInstallKind {
    LINUX_INSTALL_KIND.get_or_find(detect_linux_install_kind)
}

#[cfg(target_os = "linux")]
fn detect_linux_install_kind() -> LinuxInstallKind {
    let resolved = std::env::current_exe().ok().map(|exe| std::fs::canonicalize(&exe).unwrap_or(exe));
    let resolved_str = resolved.as_ref().map(|p| p.to_string_lossy());
    let pacman_owned = resolved.as_deref().is_some_and(pacman_owns);
    classify_linux_install(
        crate::platform::appimage::own().is_some(),
        resolved_str.as_deref(),
        Path::new("/var/lib/dpkg/info/nectarlink.list").is_file(),
        rpm_installed(),
        pacman_owned,
        Path::new("/.flatpak-info").is_file(),
    )
}

/// Whether `pacman` owns `path` (e.g. an Arch / CachyOS AUR install like `nectarlink-bin`).
#[cfg(target_os = "linux")]
fn pacman_owns(path: &Path) -> bool {
    Path::new("/var/lib/pacman").is_dir()
        && std::process::Command::new("pacman")
            .args(["-Qoq"])
            .arg(path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
}

/// Whether the `nectarlink` RPM package is installed.
#[cfg(target_os = "linux")]
fn rpm_installed() -> bool {
    std::process::Command::new("rpm")
        .args(["-q", "--quiet", "nectarlink"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(target_os = "linux")]
pub(super) fn linux_suffixes(kind: LinuxInstallKind) -> &'static [&'static str] {
    match kind {
        LinuxInstallKind::AppImage => APPIMAGE_SUFFIXES,
        LinuxInstallKind::Deb => DEB_SUFFIXES,
        LinuxInstallKind::Rpm => RPM_SUFFIXES,
        LinuxInstallKind::Tarball => TARBALL_SUFFIXES,
        LinuxInstallKind::ExternallyManaged => &[],
    }
}
