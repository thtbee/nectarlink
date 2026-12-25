// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The AppImage this program runs from, if it does.

use std::path::{Path, PathBuf};

/// The AppImage file this copy runs from. Every program an AppImage starts
/// inherits `APPIMAGE` and `APPDIR`, so an installed NectarLink opened from,
/// say, an editor's terminal finds the editor's there: only a copy that lies
/// inside `APPDIR` is one.
pub fn own() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    own_from(&exe, var("APPDIR").as_deref(), var("APPIMAGE"))
}

fn own_from(exe: &Path, appdir: Option<&Path>, appimage: Option<PathBuf>) -> Option<PathBuf> {
    let appdir = appdir.filter(|dir| dir.is_absolute() && dir.parent().is_some())?;
    // Both are resolved, in case the mount is named through a link.
    let real = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    (exe.starts_with(appdir) || real(exe).starts_with(real(appdir)))
        .then_some(appimage)
        .flatten()
        .filter(|path| path.is_absolute())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_appimage_this_copy_lies_in_is_its_own() {
        let image = || Some(PathBuf::from("/home/me/Apps/Some.AppImage"));
        let own = |exe: &str, dir: Option<&str>| own_from(Path::new(exe), dir.map(Path::new), image());
        assert_eq!(
            own("/tmp/.mount_NectarX/usr/bin/nectarlink-desktop", Some("/tmp/.mount_NectarX")),
            image()
        );
        // Started from another program's AppImage.
        assert_eq!(own("/usr/bin/nectarlink-desktop", Some("/tmp/.mount_EditorY")), None);
        assert_eq!(own("/tmp/.mount_NectarX2/usr/bin/nectarlink-desktop", Some("/tmp/.mount_NectarX")), None);
        assert_eq!(own("/usr/bin/nectarlink-desktop", None), None);
        assert_eq!(own("/usr/bin/nectarlink-desktop", Some("/")), None);
        assert_eq!(own("/usr/bin/nectarlink-desktop", Some("")), None);
        assert_eq!(
            own_from(Path::new("/tmp/.mount_N/usr/bin/x"), Some(Path::new("/tmp/.mount_N")), None),
            None
        );
    }
}
