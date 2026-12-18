// SPDX-License-Identifier: GPL-3.0-or-later
//! XDG autostart management (`~/.config/autostart/nectarlink.desktop`) on Linux.

use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use super::autostart_session::{self as session, Mechanism};

const DESKTOP_FILE_NAME: &str = "nectarlink.desktop";

/// Escapes a single argument for placement inside double quotes (`"..."`) on a
/// FreeDesktop `.desktop` `Exec=` line (`\`, `"`, `` ` ``, `$`, and literal `%`).
pub(crate) fn escape_desktop_exec_arg(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        if c == '\n' || c == '\r' || c.is_control() {
            continue;
        }
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '`' => out.push_str("\\`"),
            '$' => out.push_str("\\$"),
            '%' => out.push_str("%%"),
            _ => out.push(c),
        }
    }
    out
}

/// What a launcher should run to start this copy: the AppImage itself when
/// running from one (`exe` is then inside a mount that changes every run),
/// the script a package starts it through when there is one, otherwise `exe`.
pub fn launcher(exe: &Path) -> PathBuf {
    launcher_from(exe, std::env::var_os("APPIMAGE").map(PathBuf::from), dirs::home_dir().as_deref())
}

fn launcher_from(exe: &Path, appimage: Option<PathBuf>, home: Option<&Path>) -> PathBuf {
    match appimage {
        Some(path) if path.is_absolute() && path.is_file() => path,
        _ => wrapper_for(exe, home).unwrap_or_else(|| exe.to_path_buf()),
    }
}

/// The script the .deb, .rpm, tarball or Nix package starts `exe` through. It
/// sets up the bundled Qt, its input methods among it, which `exe` started
/// directly goes without. Only one that starts this very `exe`.
fn wrapper_for(exe: &Path, home: Option<&Path>) -> Option<PathBuf> {
    wrapper_candidates(exe, home).into_iter().find(|wrapper| starts(wrapper, exe))
}

/// Where each package puts the script for a program installed at `exe`.
fn wrapper_candidates(exe: &Path, home: Option<&Path>) -> Vec<PathBuf> {
    let (Some(name), Some(dir)) = (exe.file_name().and_then(|n| n.to_str()), exe.parent()) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    // Nix's wrapQtAppsHook: bin/.nectarlink-desktop-wrapped behind bin/nectarlink-desktop.
    if let Some(wrapped) = name.strip_prefix('.').and_then(|n| n.strip_suffix("-wrapped")) {
        found.push(dir.join(wrapped));
    }
    let above = dir.parent();
    let above_is = |want: &str| above.and_then(Path::file_name).is_some_and(|n| n == want);
    match dir.file_name().and_then(|n| n.to_str()) {
        // .deb and .rpm: /usr/lib/nectarlink/ behind /usr/bin/.
        Some("nectarlink") if above_is("lib") => {
            if let Some(usr) = above.and_then(Path::parent) {
                found.push(usr.join("bin").join(name));
            }
        }
        // The tarball as root: /opt/nectarlink/ behind /usr/local/bin/.
        Some("nectarlink") if above_is("opt") => {
            if let Some(root) = above.and_then(Path::parent) {
                found.push(root.join("usr/local/bin").join(name));
            }
        }
        // The tarball in the home folder: <data>/nectarlink-app/ behind ~/.local/bin/.
        Some("nectarlink-app") => {
            if let Some(home) = home {
                found.push(home.join(".local/bin").join(name));
            }
        }
        _ => {}
    }
    found
}

/// Whether the file at `wrapper` starts `exe`: a link to it, or a short
/// script that names it.
fn starts(wrapper: &Path, exe: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    const MAX_SCRIPT: u64 = 64 * 1024;
    if let (Ok(a), Ok(b)) = (fs::canonicalize(wrapper), fs::canonicalize(exe))
        && a == b
    {
        return true;
    }
    let Ok(meta) = fs::metadata(wrapper) else {
        return false;
    };
    if !meta.is_file() || meta.len() > MAX_SCRIPT {
        return false;
    }
    let Ok(script) = fs::read(wrapper) else {
        return false;
    };
    let exe = exe.as_os_str().as_bytes();
    !exe.is_empty() && script.windows(exe.len()).any(|w| w == exe)
}

/// The command line written into the autostart entry's `Exec=` line.
pub fn command(exe: &Path) -> String {
    format!("\"{}\" --minimized", escape_desktop_exec_arg(&exe.to_string_lossy()))
}

fn autostart_file_path_in(config_dir: &Path) -> PathBuf {
    config_dir.join("autostart").join(DESKTOP_FILE_NAME)
}

fn autostart_file_path() -> io::Result<PathBuf> {
    let config_dir = dirs::config_dir()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no XDG config directory"))?;
    Ok(autostart_file_path_in(&config_dir))
}

fn render_desktop_entry(exe: &Path) -> String {
    let cmd = command(exe);
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=NectarLink\n\
         Comment=Link your Android phone and PC\n\
         Exec={cmd}\n\
         Icon=nectarlink\n\
         Terminal=false\n\
         Categories=Utility;Network;\n\
         StartupNotify=false\n\
         X-GNOME-Autostart-enabled=true\n"
    )
}

fn set_in(config_dir: &Path, enabled: bool, exe: &Path) -> io::Result<()> {
    let path = autostart_file_path_in(config_dir);
    if enabled {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, render_desktop_entry(exe))
    } else {
        remove_file(&path)
    }
}

/// Runs `systemctl --user` with `args`: whether it succeeded, and what it printed.
type Systemctl<'a> = &'a dyn Fn(&[&str]) -> io::Result<(bool, String)>;

fn systemctl(args: &[&str]) -> io::Result<(bool, String)> {
    let out = Command::new("systemctl").arg("--user").args(args).output()?;
    Ok((out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned()))
}

/// Writes `text` to `path` through a temporary file next to it, and whether
/// that changed the file. A symlinked file (dotfiles kept in a repository) is
/// written through the link, so the repository's copy changes with it.
fn write_if_changed(path: &Path, text: &str) -> io::Result<bool> {
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if fs::read_to_string(&target).is_ok_and(|old| old == text) {
        return Ok(false);
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = target.with_extension("nectarlink-tmp");
    fs::write(&tmp, text)?;
    // The file keeps its permissions: a private config stays private.
    if let Ok(meta) = fs::metadata(&target) {
        let _ = fs::set_permissions(&tmp, meta.permissions());
    }
    fs::rename(&tmp, &target)?;
    Ok(true)
}

fn remove_file(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The compositor's config that may be edited: the first of its files that
/// exists, unless another file says it isn't the live one.
fn config_file(profile: &session::Profile, config_dir: &Path, home: &Path) -> Option<PathBuf> {
    let at = |f: &str| match f.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => config_dir.join(f),
    };
    if profile.refuse_if_present.iter().any(|f| at(f).exists()) {
        return None;
    }
    profile.files.iter().map(|f| at(f)).find(|p| p.is_file())
}

/// Starts the app at login (or stops doing so) in the way the session runs
/// programs, and takes it out of the ways it doesn't use.
fn set_for_session(
    config_dir: &Path,
    home: &Path,
    enabled: bool,
    launcher: &Path,
    var: impl Fn(&str) -> Option<String>,
    run: Systemctl,
) -> io::Result<()> {
    let session = session::detect(var);
    let profile = session::profile_for(&session);
    let config = profile.and_then(|p| config_file(p, config_dir, home));
    let unit = session::unit_path(config_dir);

    let remove_xdg = || set_in(config_dir, false, launcher);
    let remove_unit = || -> io::Result<()> {
        if unit.exists() {
            let _ = run(&["disable", session::UNIT_NAME]);
            remove_file(&unit)?;
            let _ = run(&["daemon-reload"]);
        }
        Ok(())
    };
    let remove_block = || -> io::Result<()> {
        let (Some(profile), Some(file)) = (profile, &config) else { return Ok(()) };
        let text = fs::read_to_string(file)?;
        if session::has_block(&text, profile) {
            write_if_changed(file, &session::remove_block(&text, profile))?;
        }
        Ok(())
    };

    if !enabled {
        remove_xdg()?;
        remove_unit()?;
        return remove_block();
    }

    let args = vec![launcher.to_string_lossy().into_owned(), "--minimized".to_owned()];
    let systemd = session::systemd_info(|target| run(&["is-active", target]).ok().map(|(_, out)| out));
    let (mechanism, unreliable) = session::choose(&session, systemd, config.is_some());
    match mechanism {
        Mechanism::Xdg => {
            set_in(config_dir, true, launcher)?;
            remove_unit()?;
            remove_block()?;
            if unreliable {
                tracing::warn!(
                    session = %session.id,
                    "this session may not run autostart entries; add `nectarlink-desktop --minimized` to its startup commands if the app doesn't start"
                );
            }
        }
        Mechanism::Systemd => {
            if write_if_changed(&unit, &session::unit_text(&args))? {
                let _ = run(&["daemon-reload"]);
            }
            if run(&["is-enabled", session::UNIT_NAME]).map_or(true, |(_, out)| out.trim() != "enabled") {
                let (ok, _) = run(&["enable", session::UNIT_NAME])?;
                if !ok {
                    return Err(io::Error::other("systemctl couldn't enable the autostart unit"));
                }
            }
            remove_xdg()?;
            remove_block()?;
        }
        Mechanism::Config => {
            if let (Some(profile), Some(file)) = (profile, &config) {
                let text = fs::read_to_string(file)?;
                write_if_changed(file, &session::put_block(&text, profile, &args))?;
            }
            remove_xdg()?;
            remove_unit()?;
        }
    }
    Ok(())
}

/// Starts the app at login, or stops doing so, the way this session runs
/// programs: an XDG autostart entry, a systemd user unit, or a block in the
/// compositor's config.
pub fn set(enabled: bool, exe: &Path) -> io::Result<()> {
    let path = autostart_file_path()?;
    let (Some(config_dir), Some(home)) = (path.parent().and_then(Path::parent), dirs::home_dir()) else {
        return Err(io::Error::new(io::ErrorKind::NotFound, "invalid XDG autostart path"));
    };
    set_for_session(config_dir, &home, enabled, &launcher(exe), |name| std::env::var(name).ok(), &systemctl)
}

/// Alias for enabling or disabling XDG autostart for the current executable.
pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    set(enabled, &exe).map_err(|e| e.to_string())
}

/// Whether `exe` is installed in a standard Linux application location (rather
/// than run directly from a `target/` build directory).
pub fn is_installed_location(exe: &Path) -> bool {
    if std::env::var_os("APPIMAGE").is_some() {
        return true;
    }
    let s = exe.to_string_lossy();
    if s.contains("/target/debug/") || s.contains("/target/release/") {
        return false;
    }
    exe.starts_with("/usr")
        || exe.starts_with("/opt")
        || s.contains("/.local/share/nectarlink-app/")
        || s.contains("/.local/bin/")
        || dirs::data_local_dir()
            .is_some_and(|d| exe.starts_with(&d) || exe.starts_with(d.join("nectarlink-app")))
        || dirs::executable_dir().is_some_and(|d| exe.starts_with(d))
        || dirs::home_dir().is_some_and(|h| {
            exe.starts_with(h.join(".local/share/nectarlink-app"))
                || exe.starts_with(h.join(".local/bin"))
                || exe.starts_with(h.join(".local/share"))
        })
}

/// Whether `exe` is installed in a standard Linux application location (rather
/// than run directly from a `target/` build directory).
pub fn is_installed(exe: &Path) -> bool {
    is_installed_location(exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_removes_xdg_autostart_desktop_file() {
        let dir = tempfile::tempdir().unwrap();
        let exe = Path::new("/usr/bin/nectarlink-desktop");

        assert!(!is_enabled_in(dir.path()));
        set_in(dir.path(), true, exe).unwrap();
        assert!(is_enabled_in(dir.path()));

        let desktop = fs::read_to_string(autostart_file_path_in(dir.path())).unwrap();
        assert!(desktop.contains("Exec=\"/usr/bin/nectarlink-desktop\" --minimized"));

        set_in(dir.path(), false, exe).unwrap();
        assert!(!is_enabled_in(dir.path()));
        // Removing again is a no-op.
        set_in(dir.path(), false, exe).unwrap();
    }

    /// A user manager that records what it was asked and answers like one
    /// whose graphical session is up (`xdg` adds the XDG autostart target).
    struct FakeManager {
        calls: std::cell::RefCell<Vec<String>>,
        xdg: bool,
        up: bool,
        enabled: std::cell::Cell<bool>,
    }

    impl FakeManager {
        fn new(up: bool, xdg: bool) -> Self {
            Self { calls: Default::default(), xdg, up, enabled: Default::default() }
        }

        fn run(&self, args: &[&str]) -> io::Result<(bool, String)> {
            self.calls.borrow_mut().push(args.join(" "));
            Ok(match args {
                ["is-active", "graphical-session.target"] if self.up => (true, "active\n".to_owned()),
                ["is-active", "xdg-desktop-autostart.target"] if self.xdg => (true, "active\n".to_owned()),
                ["is-active", _] => (false, "inactive\n".to_owned()),
                ["is-enabled", _] => (
                    self.enabled.get(),
                    if self.enabled.get() { "enabled\n" } else { "disabled\n" }.to_owned(),
                ),
                ["enable", _] => {
                    self.enabled.set(true);
                    (true, String::new())
                }
                ["disable", _] => {
                    self.enabled.set(false);
                    (true, String::new())
                }
                _ => (true, String::new()),
            })
        }

        fn ran(&self, call: &str) -> bool {
            self.calls.borrow().iter().any(|c| c == call)
        }
    }

    fn hyprland(name: &str) -> Option<String> {
        match name {
            "XDG_CURRENT_DESKTOP" | "XDG_SESSION_DESKTOP" => Some("Hyprland".to_owned()),
            _ => None,
        }
    }

    const EXE: &str = "/usr/bin/nectarlink-desktop";

    #[test]
    fn a_desktop_environment_gets_the_xdg_entry() {
        let dir = tempfile::tempdir().unwrap();
        let manager = FakeManager::new(true, false);
        let kde = |name: &str| (name == "XDG_CURRENT_DESKTOP").then(|| "KDE".to_owned());
        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), kde, &|a| manager.run(a)).unwrap();
        assert!(is_enabled_in(dir.path()));
        assert!(!session::unit_path(dir.path()).exists());
    }

    #[test]
    fn a_compositor_with_a_graphical_session_gets_a_user_unit() {
        let dir = tempfile::tempdir().unwrap();
        let manager = FakeManager::new(true, false);
        // An entry from an earlier version is replaced.
        set_in(dir.path(), true, Path::new(EXE)).unwrap();

        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), hyprland, &|a| manager.run(a)).unwrap();
        let unit = fs::read_to_string(session::unit_path(dir.path())).unwrap();
        assert!(unit.contains("ExecStart=/usr/bin/nectarlink-desktop --minimized\n"));
        assert!(manager.ran("daemon-reload"));
        assert!(manager.ran("enable nectarlink-autostart.service"));
        assert!(!is_enabled_in(dir.path()));

        // Starting again with nothing changed doesn't touch systemd's units.
        let again = FakeManager::new(true, false);
        again.enabled.set(true);
        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), hyprland, &|a| again.run(a)).unwrap();
        assert!(!again.ran("daemon-reload"));
        assert!(!again.ran("enable nectarlink-autostart.service"));

        // Turning it off removes the unit.
        set_for_session(dir.path(), dir.path(), false, Path::new(EXE), hyprland, &|a| again.run(a)).unwrap();
        assert!(!session::unit_path(dir.path()).exists());
        assert!(again.ran("disable nectarlink-autostart.service"));
    }

    #[test]
    fn a_compositor_without_systemd_gets_a_block_in_its_config() {
        let dir = tempfile::tempdir().unwrap();
        let conf = dir.path().join("sway/config");
        fs::create_dir_all(conf.parent().unwrap()).unwrap();
        fs::write(&conf, "set $mod Mod4\n").unwrap();
        let manager = FakeManager::new(false, false);
        let sway = |name: &str| (name == "XDG_CURRENT_DESKTOP").then(|| "sway".to_owned());

        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), sway, &|a| manager.run(a)).unwrap();
        let text = fs::read_to_string(&conf).unwrap();
        assert!(text.starts_with("set $mod Mod4\n"));
        assert!(text.contains("exec /usr/bin/nectarlink-desktop --minimized\n"));
        assert!(!is_enabled_in(dir.path()));

        set_for_session(dir.path(), dir.path(), false, Path::new(EXE), sway, &|a| manager.run(a)).unwrap();
        assert_eq!(fs::read_to_string(&conf).unwrap(), "set $mod Mod4\n");
    }

    #[test]
    fn hyprland_conf_is_left_alone_next_to_a_lua_config() {
        let dir = tempfile::tempdir().unwrap();
        let hypr = dir.path().join("hypr");
        fs::create_dir_all(&hypr).unwrap();
        fs::write(hypr.join("hyprland.conf"), "monitor=,preferred,auto,1\n").unwrap();
        fs::write(hypr.join("hyprland.lua"), "-- live config\n").unwrap();
        let manager = FakeManager::new(false, false);

        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), hyprland, &|a| manager.run(a)).unwrap();
        assert_eq!(fs::read_to_string(hypr.join("hyprland.conf")).unwrap(), "monitor=,preferred,auto,1\n");
        // Nothing else is known to run it, so the XDG entry stays as the last resort.
        assert!(is_enabled_in(dir.path()));
    }

    #[test]
    fn a_config_written_through_a_symlink_changes_the_target() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("dotfiles");
        fs::create_dir_all(&repo).unwrap();
        fs::write(repo.join("config"), "x\n").unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(repo.join("config"), &link).unwrap();

        assert!(write_if_changed(&link, "y\n").unwrap());
        assert!(link.is_symlink());
        assert_eq!(fs::read_to_string(repo.join("config")).unwrap(), "y\n");
        assert!(!write_if_changed(&link, "y\n").unwrap());
    }

    #[test]
    fn a_private_config_stays_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config");
        fs::write(&file, "x\n").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();

        assert!(write_if_changed(&file, "y\n").unwrap());
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_launcher_path_with_spaces_is_quoted_for_each_way() {
        let spaced = Path::new("/opt/my apps/nectarlink-desktop");

        let dir = tempfile::tempdir().unwrap();
        let manager = FakeManager::new(true, false);
        set_for_session(dir.path(), dir.path(), true, spaced, hyprland, &|a| manager.run(a)).unwrap();
        let unit = fs::read_to_string(session::unit_path(dir.path())).unwrap();
        assert!(unit.contains("ExecStart=\"/opt/my apps/nectarlink-desktop\" --minimized\n"));

        let dir = tempfile::tempdir().unwrap();
        let conf = dir.path().join("i3/config");
        fs::create_dir_all(conf.parent().unwrap()).unwrap();
        fs::write(&conf, "").unwrap();
        let manager = FakeManager::new(false, false);
        let i3 = |name: &str| (name == "XDG_CURRENT_DESKTOP").then(|| "i3".to_owned());
        set_for_session(dir.path(), dir.path(), true, spaced, i3, &|a| manager.run(a)).unwrap();
        let text = fs::read_to_string(&conf).unwrap();
        assert!(text.contains("exec --no-startup-id '/opt/my apps/nectarlink-desktop' --minimized\n"));
    }

    #[test]
    fn a_config_without_a_final_newline_keeps_its_last_line() {
        let dir = tempfile::tempdir().unwrap();
        let conf = dir.path().join("sway/config");
        fs::create_dir_all(conf.parent().unwrap()).unwrap();
        fs::write(&conf, "set $mod Mod4").unwrap();
        let manager = FakeManager::new(false, false);
        let sway = |name: &str| (name == "XDG_CURRENT_DESKTOP").then(|| "sway".to_owned());

        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), sway, &|a| manager.run(a)).unwrap();
        assert!(fs::read_to_string(&conf).unwrap().starts_with("set $mod Mod4\n\n"));
        set_for_session(dir.path(), dir.path(), false, Path::new(EXE), sway, &|a| manager.run(a)).unwrap();
        assert_eq!(fs::read_to_string(&conf).unwrap(), "set $mod Mod4\n");
    }

    #[test]
    fn the_config_in_the_home_folder_is_used_when_the_xdg_one_is_missing() {
        let config = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let conf = home.path().join(".sway/config");
        fs::create_dir_all(conf.parent().unwrap()).unwrap();
        fs::write(&conf, "# old layout\n").unwrap();
        let manager = FakeManager::new(false, false);
        let sway = |name: &str| (name == "XDG_CURRENT_DESKTOP").then(|| "sway".to_owned());

        set_for_session(config.path(), home.path(), true, Path::new(EXE), sway, &|a| manager.run(a)).unwrap();
        assert!(fs::read_to_string(&conf).unwrap().contains("exec /usr/bin/nectarlink-desktop --minimized"));
    }

    #[test]
    fn a_compositor_with_no_config_and_no_systemd_falls_back_to_the_xdg_entry() {
        let dir = tempfile::tempdir().unwrap();
        let manager = FakeManager::new(false, false);
        let sway = |name: &str| (name == "XDG_CURRENT_DESKTOP").then(|| "sway".to_owned());
        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), sway, &|a| manager.run(a)).unwrap();
        assert!(is_enabled_in(dir.path()));
        assert!(!session::unit_path(dir.path()).exists());
    }

    #[test]
    fn a_leftover_from_another_way_is_removed_when_the_session_changes() {
        let dir = tempfile::tempdir().unwrap();
        // The unit from a Hyprland session, then the same account in KDE.
        let manager = FakeManager::new(true, false);
        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), hyprland, &|a| manager.run(a)).unwrap();
        assert!(session::unit_path(dir.path()).exists());
        let kde = |name: &str| (name == "XDG_CURRENT_DESKTOP").then(|| "KDE".to_owned());
        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), kde, &|a| manager.run(a)).unwrap();
        assert!(is_enabled_in(dir.path()));
        assert!(!session::unit_path(dir.path()).exists());
        assert!(manager.ran("disable nectarlink-autostart.service"));
    }

    #[test]
    fn a_refused_enable_is_an_error_and_leaves_no_xdg_entry() {
        let dir = tempfile::tempdir().unwrap();
        let refuse = |args: &[&str]| -> io::Result<(bool, String)> {
            Ok(match args {
                ["is-active", "graphical-session.target"] => (true, "active\n".to_owned()),
                ["is-active", _] => (false, "inactive\n".to_owned()),
                ["is-enabled", _] => (false, "disabled\n".to_owned()),
                ["enable", _] => (false, String::new()),
                _ => (true, String::new()),
            })
        };
        let result = set_for_session(dir.path(), dir.path(), true, Path::new(EXE), hyprland, &refuse);
        assert!(result.is_err());
        assert!(!is_enabled_in(dir.path()));
    }

    #[test]
    fn turning_it_off_when_nothing_was_set_up_is_fine() {
        let dir = tempfile::tempdir().unwrap();
        let manager = FakeManager::new(true, false);
        set_for_session(dir.path(), dir.path(), false, Path::new(EXE), hyprland, &|a| manager.run(a))
            .unwrap();
        assert!(manager.calls.borrow().is_empty());
    }

    #[test]
    fn detects_installed_vs_build_paths() {
        assert!(is_installed(Path::new("/usr/bin/nectarlink-desktop")));
        assert!(is_installed(Path::new("/usr/local/bin/nectarlink-desktop")));
        assert!(is_installed(Path::new("/opt/nectarlink/nectarlink-desktop")));
        assert!(is_installed_location(Path::new(
            "/home/user/.local/share/nectarlink-app/nectarlink-desktop"
        )));
        assert!(is_installed_location(Path::new("/home/user/.local/bin/nectarlink-desktop")));
        assert!(!is_installed(Path::new("/home/user/repo/target/debug/nectarlink-desktop")));
        assert!(!is_installed(Path::new("/home/user/repo/target/release/nectarlink-desktop")));
    }

    #[test]
    fn launchers_run_the_appimage_not_its_mount() {
        let dir = tempfile::tempdir().unwrap();
        let appimage = dir.path().join("Nectarlink-0.1.5-x86_64.AppImage");
        fs::write(&appimage, b"").unwrap();
        let mounted = Path::new("/tmp/.mount_NectarAbc123/usr/bin/nectarlink-desktop");
        assert_eq!(launcher_from(mounted, Some(appimage.clone()), None), appimage);
        // Not from an AppImage, or one that isn't there: the program itself.
        let exe = Path::new("/nonexistent/usr/lib/nectarlink/nectarlink-desktop");
        assert_eq!(launcher_from(exe, None, None), exe);
        assert_eq!(launcher_from(exe, Some(dir.path().join("gone.AppImage")), None), exe);
        assert_eq!(launcher_from(exe, Some(PathBuf::from("relative.AppImage")), None), exe);
    }

    /// Writes a stand-in file at `path`, with its folders.
    fn put(path: &Path, contents: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    /// A launcher script like the packages', starting `exe`.
    fn script_for(exe: &Path) -> String {
        format!("#!/usr/bin/env sh\nexport QT_IM_MODULES=\"fcitx;ibus\"\nexec {} \"$@\"\n", exe.display())
    }

    #[test]
    fn launchers_run_the_package_script_that_starts_this_copy() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let home = root.join("home/user");
        // .deb and .rpm.
        let deb = root.join("usr/lib/nectarlink/nectarlink-desktop");
        put(&deb, "");
        let deb_script = root.join("usr/bin/nectarlink-desktop");
        assert_eq!(launcher_from(&deb, None, Some(&home)), deb, "no script yet");
        put(&deb_script, &script_for(&deb));
        assert_eq!(launcher_from(&deb, None, Some(&home)), deb_script);
        // The tarball as root.
        let opt = root.join("opt/nectarlink/nectarlink-desktop");
        put(&opt, "");
        let opt_script = root.join("usr/local/bin/nectarlink-desktop");
        put(&opt_script, &script_for(&opt));
        assert_eq!(launcher_from(&opt, None, Some(&home)), opt_script);
        // The tarball in the home folder: its script, and the link it makes without a private Qt.
        let user = home.join(".local/share/nectarlink-app/nectarlink-desktop");
        put(&user, "");
        let user_script = home.join(".local/bin/nectarlink-desktop");
        put(&user_script, &script_for(&user));
        assert_eq!(launcher_from(&user, None, Some(&home)), user_script);
        fs::remove_file(&user_script).unwrap();
        std::os::unix::fs::symlink(&user, &user_script).unwrap();
        assert_eq!(launcher_from(&user, None, Some(&home)), user_script);
        // Nix.
        let nix = root.join("nix/store/abc-nectarlink/bin/.nectarlink-desktop-wrapped");
        put(&nix, "");
        let nix_script = root.join("nix/store/abc-nectarlink/bin/nectarlink-desktop");
        put(&nix_script, &script_for(&nix));
        assert_eq!(launcher_from(&nix, None, Some(&home)), nix_script);
        // An AppImage still runs as itself.
        let appimage = root.join("Nectarlink-0.1.7-x86_64.AppImage");
        put(&appimage, "");
        assert_eq!(launcher_from(&deb, Some(appimage.clone()), Some(&home)), appimage);
    }

    #[test]
    fn launchers_skip_a_script_that_starts_another_copy() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let deb = root.join("usr/lib/nectarlink/nectarlink-desktop");
        put(&deb, "");
        put(
            &root.join("usr/bin/nectarlink-desktop"),
            &script_for(Path::new("/somewhere/else/nectarlink-desktop")),
        );
        assert_eq!(launcher_from(&deb, None, None), deb);
        // A build folder is the program itself.
        let build = root.join("src/target/release/nectarlink-desktop");
        put(&build, "");
        assert_eq!(launcher_from(&build, None, None), build);
    }

    #[test]
    fn command_escapes_desktop_entry_special_characters() {
        let exe = Path::new("/opt/my \"quoted\" $dir`1`\\bin%20/nectarlink-desktop");
        assert_eq!(
            command(exe),
            r#""/opt/my \"quoted\" \$dir\`1\`\\bin%%20/nectarlink-desktop" --minimized"#
        );
    }

    /// Whether the autostart entry under `config_dir` is there and turned on.
    fn is_enabled_in(config_dir: &Path) -> bool {
        let path = autostart_file_path_in(config_dir);
        let Ok(contents) = fs::read_to_string(path) else {
            return false;
        };
        !contents.lines().any(|line| {
            let t = line.trim();
            t.eq_ignore_ascii_case("Hidden=true") || t.eq_ignore_ascii_case("X-GNOME-Autostart-enabled=false")
        })
    }
}
