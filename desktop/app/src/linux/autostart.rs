// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! XDG autostart management (`~/.config/autostart/nectarlink.desktop`) on Linux.

use std::{
    fs,
    io::{self, Write as _},
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    time::Duration,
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
/// a Nix copy as its profile has it, the script a package starts it through
/// when there is one, otherwise `exe`.
pub fn launcher(exe: &Path) -> PathBuf {
    let appimage = super::appimage::own();
    if appimage.is_none()
        && let Some(in_profile) = nix_launcher(exe)
    {
        return in_profile;
    }
    launcher_from(exe, appimage, dirs::home_dir().as_deref())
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

/// Where Nix keeps every package.
const NIX_STORE: &str = "/nix/store";

/// How to start NectarLink when `exe` is a copy from Nix and a profile has it
/// installed: through that profile. A copy's own place in the store is another
/// one after every update, and an entry with the old one would go on starting
/// the old version, or nothing once Nix has cleaned up. The profile's may be
/// another version than `exe`, which runs on after an update or comes from
/// `nix run`. `None` when no profile has NectarLink.
fn nix_launcher(exe: &Path) -> Option<PathBuf> {
    let store = Path::new(NIX_STORE);
    // Looking at the profiles is only for a copy from the store.
    if !exe.starts_with(store) {
        return None;
    }
    let profiles = nix_profiles(std::env::var("NIX_PROFILES").ok(), dirs::home_dir(), dirs::state_dir());
    nix_launcher_in(exe, store, &profiles)
}

fn nix_launcher_in(exe: &Path, store: &Path, profiles: &[PathBuf]) -> Option<PathBuf> {
    if !exe.starts_with(store) {
        return None;
    }
    let name = exe.file_name()?.to_str()?;
    // Behind wrapQtAppsHook's script, `exe` is .nectarlink-desktop-wrapped.
    let name = name.strip_prefix('.').and_then(|n| n.strip_suffix("-wrapped")).unwrap_or(name);
    profiles
        .iter()
        .map(|profile| profile.join("bin").join(name))
        .find(|program| fs::canonicalize(program).is_ok_and(|real| real.is_file() && real.starts_with(store)))
}

/// The Nix profiles whose programs this user has, the user's own first:
/// `NIX_PROFILES` (which lists them the other way round), then the usual
/// places, for a session that doesn't set it.
fn nix_profiles(listed: Option<String>, home: Option<PathBuf>, state: Option<PathBuf>) -> Vec<PathBuf> {
    let listed = listed.unwrap_or_default();
    let mut found: Vec<PathBuf> =
        listed.split_whitespace().rev().map(PathBuf::from).filter(|p| p.is_absolute()).collect();
    if let Some(home) = home {
        if let Some(user) = home.file_name() {
            found.push(Path::new("/etc/profiles/per-user").join(user));
        }
        found.push(home.join(".nix-profile"));
    }
    if let Some(state) = state {
        found.push(state.join("nix/profile"));
    }
    found.push(PathBuf::from("/run/current-system/sw"));
    found.push(PathBuf::from("/nix/var/nix/profiles/default"));
    found
}

/// The command line written into the autostart entry's `Exec=` line.
pub fn command(exe: &Path) -> String {
    format!("\"{}\" --minimized", escape_desktop_exec_arg(&exe.to_string_lossy()))
}

/// `path` as a desktop entry's `TryExec=`, which hides an entry whose program
/// is gone: what `apt remove` leaves in the home folder disappears by itself.
pub(crate) fn try_exec(path: &Path) -> String {
    let path = path.to_string_lossy();
    path.chars().filter(|c| !c.is_control()).collect::<String>().replace('\\', "\\\\")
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
    let program = try_exec(exe);
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=NectarLink\n\
         Comment=Link your Android phone and PC\n\
         Exec={cmd}\n\
         TryExec={program}\n\
         Icon=nectarlink\n\
         Terminal=false\n\
         Categories=Utility;Network;\n\
         StartupNotify=false\n\
         X-GNOME-Autostart-enabled=true\n"
    )
}

/// Notes that the app wrote the entry and hasn't taken it out itself: when
/// it's gone all the same, the user removed it in the desktop's settings.
fn written_note(config_dir: &Path) -> PathBuf {
    config_dir.join("nectarlink").join("starts-at-login")
}

fn set_in(config_dir: &Path, enabled: bool, exe: &Path) -> io::Result<()> {
    let path = autostart_file_path_in(config_dir);
    let note = written_note(config_dir);
    if enabled {
        write_if_changed(&path, &render_desktop_entry(exe))?;
        write_if_changed(&note, "")?;
        Ok(())
    } else {
        remove_file(&note)?;
        remove_file(&path)
    }
}

/// Whether an entry's text says it's off, as desktops' startup settings write it.
fn says_off(entry: &str) -> bool {
    entry.lines().any(|line| {
        let line: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        line.eq_ignore_ascii_case("Hidden=true")
            || line.eq_ignore_ascii_case("X-GNOME-Autostart-enabled=false")
    })
}

/// Whether the user turned the entry off, or removed it, in the desktop's own
/// startup settings.
fn turned_off_in(config_dir: &Path) -> bool {
    match fs::read_to_string(autostart_file_path_in(config_dir)) {
        Ok(entry) => says_off(&entry),
        Err(e) => e.kind() == io::ErrorKind::NotFound && written_note(config_dir).exists(),
    }
}

/// Whether the desktop's own startup settings say not to start the app, in a
/// session that goes by them.
pub fn turned_off_by_desktop() -> bool {
    let desktop = session::detect(|name| std::env::var(name).ok()).kind == session::Kind::Desktop;
    desktop && dirs::config_dir().is_some_and(|dir| turned_off_in(&dir))
}

/// Runs `systemctl --user` with `args`: whether it succeeded, and what it printed.
type Systemctl<'a> = &'a dyn Fn(&[&str]) -> io::Result<(bool, String)>;

/// How long one `systemctl --user` call may take: a user manager that hangs
/// mustn't hold up the app's start.
const SYSTEMCTL_TIMEOUT: Duration = Duration::from_secs(3);

fn systemctl(args: &[&str]) -> io::Result<(bool, String)> {
    let all: Vec<&str> = std::iter::once("--user").chain(args.iter().copied()).collect();
    let out = super::run_cmd_timeout("systemctl", &all, SYSTEMCTL_TIMEOUT).ok_or_else(|| {
        io::Error::new(io::ErrorKind::TimedOut, "systemctl --user didn't start or didn't answer in time")
    })?;
    Ok((out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned()))
}

/// Writes `text` to `path` through a temporary file next to it, and whether
/// that changed the file. A symlinked file (dotfiles kept in a repository) is
/// written through the link, so the repository's copy changes with it. The
/// file keeps its permissions (a private config stays private, a script
/// stays runnable), and one the user can't write is refused rather than
/// replaced.
pub(crate) fn write_if_changed(path: &Path, text: &str) -> io::Result<bool> {
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let old = match fs::metadata(&target) {
        Ok(meta) => Some(meta),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    if old.is_some() {
        if fs::read(&target).is_ok_and(|bytes| bytes == text.as_bytes()) {
            return Ok(false);
        }
        // Renaming over it would get past its permissions: ask for them the
        // way an editor writing it in place would.
        fs::OpenOptions::new().write(true).open(&target)?;
    }
    let parent = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    // A new name each time, readable only by the user until it has the
    // file's own permissions.
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(text.as_bytes())?;
    tmp.as_file().sync_all()?;
    let mode = old.map_or(0o644, |meta| meta.permissions().mode() & 0o7777);
    fs::set_permissions(tmp.path(), fs::Permissions::from_mode(mode))?;
    tmp.persist(&target).map_err(|e| e.error)?;
    Ok(true)
}

fn remove_file(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Where a profile's file `f` is: under the config directory, or the home
/// folder when it starts with `~/`.
fn config_path(f: &str, config_dir: &Path, home: &Path) -> PathBuf {
    match f.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => config_dir.join(f),
    }
}

/// The compositor's config that may be edited: the first of its files that
/// exists, unless another file says it isn't the live one.
fn config_file(profile: &session::Profile, config_dir: &Path, home: &Path) -> Option<PathBuf> {
    let at = |f: &str| config_path(f, config_dir, home);
    if profile.refuse_if_present.iter().any(|f| at(f).exists()) {
        return None;
    }
    profile.files.iter().map(|f| at(f)).find(|p| p.is_file())
}

fn broken_block(file: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "{}: the NectarLink at login block has a marker line missing or repeated, so it's left as it is; fix or remove those lines by hand",
            file.display()
        ),
    )
}

fn same_file(a: &Path, b: &Path) -> bool {
    matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

/// Changes the block in every compositor config that mentions one, other
/// than `keep` (the file in use): `change` gives what the file should hold.
/// Goes on past a file it can't change, and gives the first error.
fn change_blocks(
    config_dir: &Path,
    home: &Path,
    keep: Option<&Path>,
    change: impl Fn(&Path, &str, &session::Profile) -> io::Result<String>,
) -> io::Result<()> {
    let mut result = Ok(());
    for profile in session::PROFILES {
        for f in profile.files {
            let file = config_path(f, config_dir, home);
            if !file.is_file() || keep.is_some_and(|keep| same_file(keep, &file)) {
                continue;
            }
            let outcome = (|| -> io::Result<()> {
                let bytes = fs::read(&file)?;
                let mark = session::MARK.as_bytes();
                if !bytes.windows(mark.len()).any(|w| w == mark) {
                    return Ok(());
                }
                let text =
                    String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
                write_if_changed(&file, &change(&file, &text, profile)?).map(drop)
            })();
            if let Err(e) = outcome
                && result.is_ok()
            {
                result = Err(e);
            }
        }
    }
    result
}

/// Takes the block out of every compositor config there is, whichever
/// session added it.
fn remove_blocks(config_dir: &Path, home: &Path) -> io::Result<()> {
    change_blocks(config_dir, home, None, |file, text, profile| {
        session::remove_block(text, profile).ok_or_else(|| broken_block(file))
    })
}

/// Points the XDG entry, when there is one, at `launcher`.
fn follow_xdg(config_dir: &Path, launcher: &Path) -> io::Result<()> {
    let path = autostart_file_path_in(config_dir);
    let Ok(entry) = fs::read_to_string(&path) else { return Ok(()) };
    let exec = format!("Exec={}", command(launcher));
    if says_off(&entry) {
        return Ok(());
    }
    if entry.lines().any(|l| l.trim() == exec) {
        return Ok(());
    }
    set_in(config_dir, true, launcher)
}

/// Points the ways other sessions start the app at `launcher`, when the app
/// has moved since they were written (a new AppImage, another install).
/// Only what is already there changes: nothing is added, and nothing moves
/// within a file.
fn follow_the_app(
    config_dir: &Path,
    home: &Path,
    launcher: &Path,
    args: Option<&[String]>,
    keep: Option<&Path>,
    mechanism: Mechanism,
    run: Systemctl,
) -> io::Result<()> {
    let xdg = || if mechanism == Mechanism::Xdg { Ok(()) } else { follow_xdg(config_dir, launcher) };
    let unit = || -> io::Result<()> {
        let path = session::unit_path(config_dir);
        if mechanism == Mechanism::Systemd || !path.is_file() {
            return Ok(());
        }
        let text = args.and_then(session::unit_text).ok_or_else(|| unwritable(&path))?;
        if write_if_changed(&path, &text)? {
            let _ = run(&["daemon-reload"]);
        }
        Ok(())
    };
    let blocks = || {
        change_blocks(config_dir, home, keep, |file, text, profile| {
            if session::find_block(text, profile) == session::Block::None {
                return Ok(text.to_owned());
            }
            let line = args
                .and_then(|a| (profile.line)(a))
                .filter(|_| session::can_hold_block(text, profile))
                .ok_or_else(|| unwritable(file))?;
            session::update_block(text, profile, &line).ok_or_else(|| broken_block(file))
        })
    };
    [xdg(), unit(), blocks()].into_iter().collect()
}

fn unwritable(file: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{}: the app's path can't be written there, so it's left as it is", file.display()),
    )
}

/// Logs a failed update of a way this session doesn't use. Starting at login
/// here works without it, so it isn't an error for the switch.
fn tidy(result: io::Result<()>) {
    if let Err(e) = result {
        tracing::warn!(error = %e, "can't update another way of starting at login");
    }
}

/// Starts the app at login (or stops doing so) in the way the session runs
/// programs. Turning it on leaves the ways other sessions use in place, so a
/// user who logs into more than one keeps it in each: where a session runs
/// two of them, the second copy exits at once (`quiet_second_start` in
/// main.rs). Turning it off removes every way, whichever session added it.
fn set_for_session(
    config_dir: &Path,
    home: &Path,
    enabled: bool,
    launcher: &Path,
    var: impl Fn(&str) -> Option<String>,
    run: Systemctl,
) -> io::Result<()> {
    let unit = session::unit_path(config_dir);

    if !enabled {
        let wants = session::wants_path(config_dir);
        let remove_unit = || -> io::Result<()> {
            let there = |p: &Path| p.symlink_metadata().is_ok();
            if !there(&unit) && !there(&wants) {
                return Ok(());
            }
            let _ = run(&["disable", session::UNIT_NAME]);
            remove_file(&wants)?;
            remove_file(&unit)?;
            let _ = run(&["daemon-reload"]);
            Ok(())
        };
        // Each is tried even when one fails.
        let results = [set_in(config_dir, false, launcher), remove_unit(), remove_blocks(config_dir, home)];
        return results.into_iter().collect();
    }

    let (session, systemd) = probe(var, run);
    // A path that isn't UTF-8 can't be written into a unit or a config line.
    let args = launcher.to_str().map(|l| vec![l.to_owned(), "--minimized".to_owned()]);
    // The compositor's config, when the block can go in it: the file, what
    // it holds, and the line to put there.
    let config = session::profile_for(&session).and_then(|profile| {
        let line = (profile.line)(args.as_deref()?)?;
        let file = config_file(profile, config_dir, home)?;
        let text = fs::read_to_string(&file).ok()?;
        session::can_hold_block(&text, profile).then_some((profile, file, text, line))
    });
    let (mechanism, unreliable) = session::choose(&session, systemd, config.is_some());
    let mut in_use = None;
    match mechanism {
        Mechanism::Xdg => {
            set_in(config_dir, true, launcher)?;
            if unreliable {
                tracing::warn!(
                    session = %session.id,
                    "this session may not run autostart entries; add `nectarlink-desktop --minimized` to its startup commands if the app doesn't start"
                );
            }
        }
        Mechanism::Systemd => {
            let text = args.as_deref().and_then(session::unit_text).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "the app's path can't be written into a systemd unit",
                )
            })?;
            if write_if_changed(&unit, &text)? {
                let _ = run(&["daemon-reload"]);
            }
            if run(&["is-enabled", session::UNIT_NAME]).map_or(true, |(_, out)| out.trim() != "enabled") {
                let (ok, _) = run(&["enable", session::UNIT_NAME])?;
                if !ok {
                    return Err(io::Error::other("systemctl couldn't enable the autostart unit"));
                }
            }
        }
        Mechanism::Config => {
            let Some((profile, file, text, line)) = config else {
                return Err(io::Error::other("no compositor config to start the app from"));
            };
            let with = session::put_block(&text, profile, &line).ok_or_else(|| broken_block(&file))?;
            write_if_changed(&file, &with)?;
            in_use = Some(file);
        }
    }
    tidy(follow_the_app(config_dir, home, launcher, args.as_deref(), in_use.as_deref(), mechanism, run));
    Ok(())
}

/// What kind of session this is, and which of systemd's targets are up. A
/// full desktop runs the XDG entry: no need to ask systemd.
fn probe(var: impl Fn(&str) -> Option<String>, run: Systemctl) -> (session::Session, session::Systemd) {
    let session = session::detect(var);
    let systemd = if session.kind == session::Kind::Desktop {
        session::Systemd::default()
    } else {
        session::systemd_info(|target| run(&["is-active", target]).ok().map(|(_, out)| out))
    };
    (session, systemd)
}

/// Whether a unit or a compositor's block that this session runs is in
/// place, whoever put it there.
fn set_up_here(
    session: &session::Session,
    systemd: session::Systemd,
    config_dir: &Path,
    home: &Path,
) -> bool {
    let there = |p: &Path| p.symlink_metadata().is_ok();
    let unit = systemd.available
        && systemd.graphical_target
        && session::unit_path(config_dir).is_file()
        && there(&session::wants_path(config_dir));
    let block = || {
        session::profile_for(session).is_some_and(|profile| {
            config_file(profile, config_dir, home)
                .and_then(|file| fs::read_to_string(file).ok())
                .is_some_and(|text| session::find_block(&text, profile) != session::Block::None)
        })
    };
    unit || block()
}

/// Starting at login before the user has used the switch. An installed copy
/// starts through the XDG entry where the session runs it. A unit or a block
/// in the compositor's config is only written once the user turns the switch
/// on, and one already there is left as it is: only the switch takes it out.
/// Gives whether the app starts at login in this session.
fn default_for_session(
    config_dir: &Path,
    home: &Path,
    installed: bool,
    launcher: &Path,
    var: impl Fn(&str) -> Option<String>,
    run: Systemctl,
) -> io::Result<bool> {
    let (session, systemd) = probe(var, run);
    if installed && session::xdg_by_default(&session, systemd) {
        if turned_off_in(config_dir) {
            return Ok(false);
        }
        set_in(config_dir, true, launcher)?;
        return Ok(true);
    }
    if installed {
        tidy(follow_xdg(config_dir, launcher));
    } else {
        set_in(config_dir, false, launcher)?;
    }
    Ok(set_up_here(&session, systemd, config_dir, home))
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

/// Starting at login while the user hasn't used the switch (see
/// `default_for_session`): whether the app starts at login in this session.
/// May ask systemd: keep it off the GUI thread.
pub fn set_default(exe: &Path) -> io::Result<bool> {
    let path = autostart_file_path()?;
    let (Some(config_dir), Some(home)) = (path.parent().and_then(Path::parent), dirs::home_dir()) else {
        return Err(io::Error::new(io::ErrorKind::NotFound, "invalid XDG autostart path"));
    };
    let installed = is_installed(exe);
    default_for_session(
        config_dir,
        &home,
        installed,
        &launcher(exe),
        |name| std::env::var(name).ok(),
        &systemctl,
    )
}

/// Whether `exe` is installed in a standard Linux application location or a Nix
/// profile (rather than run directly from a `target/` build directory).
pub fn is_installed_location(exe: &Path) -> bool {
    if super::appimage::own().is_some() {
        return true;
    }
    let s = exe.to_string_lossy();
    if s.contains("/target/debug/") || s.contains("/target/release/") {
        return false;
    }
    exe.starts_with("/usr")
        || exe.starts_with("/opt")
        || nix_launcher(exe).is_some()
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
        // An entry from an earlier version stays: a desktop session may run it.
        set_in(dir.path(), true, Path::new(EXE)).unwrap();

        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), hyprland, &|a| manager.run(a)).unwrap();
        let unit = fs::read_to_string(session::unit_path(dir.path())).unwrap();
        assert!(unit.contains("ExecStart=/usr/bin/nectarlink-desktop --minimized\n"));
        assert!(manager.ran("daemon-reload"));
        assert!(manager.ran("enable nectarlink-autostart.service"));
        assert!(is_enabled_in(dir.path()));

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
    fn another_session_s_unit_stays_when_a_desktop_turns_it_on() {
        let dir = tempfile::tempdir().unwrap();
        // The unit from a Hyprland session, then the same account in KDE.
        let manager = FakeManager::new(true, false);
        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), hyprland, &|a| manager.run(a)).unwrap();
        let kde = FakeManager::new(true, false);
        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), named("KDE"), &|a| kde.run(a)).unwrap();
        assert!(is_enabled_in(dir.path()));
        assert!(session::unit_path(dir.path()).exists());
        assert!(kde.calls.borrow().is_empty(), "{:?}", kde.calls.borrow());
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

    fn named(id: &'static str) -> impl Fn(&str) -> Option<String> {
        move |name: &str| (name == "XDG_CURRENT_DESKTOP").then(|| id.to_owned())
    }

    #[test]
    fn a_full_desktop_never_asks_systemd() {
        let dir = tempfile::tempdir().unwrap();
        let manager = FakeManager::new(true, false);
        for desktop in ["GNOME", "KDE", "XFCE"] {
            set_for_session(dir.path(), dir.path(), true, Path::new(EXE), named(desktop), &|a| {
                manager.run(a)
            })
            .unwrap();
        }
        assert!(manager.calls.borrow().is_empty(), "{:?}", manager.calls.borrow());
        assert!(is_enabled_in(dir.path()));
    }

    #[test]
    fn a_script_keeps_its_mode_when_edited() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let rc = dir.path().join("bspwm/bspwmrc");
        put(&rc, "#!/bin/sh\nbspc monitor -d I II III\n");
        fs::set_permissions(&rc, fs::Permissions::from_mode(0o755)).unwrap();
        let manager = FakeManager::new(false, false);

        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), named("bspwm"), &|a| manager.run(a))
            .unwrap();
        let text = fs::read_to_string(&rc).unwrap();
        assert!(text.starts_with("#!/bin/sh\n# >>> NectarLink at login"), "{text}");
        assert!(text.contains("\n/usr/bin/nectarlink-desktop --minimized &\n"));
        assert_eq!(fs::metadata(&rc).unwrap().permissions().mode() & 0o7777, 0o755);
        // Nothing else is left in the folder: the temporary file was renamed into place.
        assert_eq!(fs::read_dir(rc.parent().unwrap()).unwrap().count(), 1);

        set_for_session(dir.path(), dir.path(), false, Path::new(EXE), named("bspwm"), &|a| manager.run(a))
            .unwrap();
        assert_eq!(fs::read_to_string(&rc).unwrap(), "#!/bin/sh\nbspc monitor -d I II III\n");
        assert_eq!(fs::metadata(&rc).unwrap().permissions().mode() & 0o7777, 0o755);
    }

    #[test]
    fn a_file_the_user_cant_write_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config");
        fs::write(&file, "x\n").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o444)).unwrap();
        if fs::OpenOptions::new().write(true).open(&file).is_ok() {
            return; // Running as root, who can write it anyway.
        }
        assert!(write_if_changed(&file, "y\n").is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "x\n");
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o444);
    }

    #[test]
    fn a_script_in_another_language_falls_back_to_the_xdg_entry() {
        let dir = tempfile::tempdir().unwrap();
        let init = dir.path().join("river/init");
        let fish = "#!/usr/bin/env fish\nriverctl map normal Super Q close\n";
        put(&init, fish);
        let manager = FakeManager::new(false, false);

        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), named("river"), &|a| manager.run(a))
            .unwrap();
        assert_eq!(fs::read_to_string(&init).unwrap(), fish);
        assert!(is_enabled_in(dir.path()));
    }

    #[test]
    fn a_path_a_window_manager_would_change_falls_back_to_the_xdg_entry() {
        let dir = tempfile::tempdir().unwrap();
        let conf = dir.path().join("hypr/hyprland.conf");
        put(&conf, "monitor=,preferred,auto,1\n");
        let manager = FakeManager::new(false, false);

        let odd = Path::new("/opt/$HOME #1/nectarlink-desktop");
        set_for_session(dir.path(), dir.path(), true, odd, hyprland, &|a| manager.run(a)).unwrap();
        assert_eq!(fs::read_to_string(&conf).unwrap(), "monitor=,preferred,auto,1\n");
        assert!(is_enabled_in(dir.path()));
    }

    #[test]
    fn a_path_with_a_line_break_is_refused_for_the_unit() {
        let dir = tempfile::tempdir().unwrap();
        let manager = FakeManager::new(true, false);
        let sneaky = Path::new("/opt/x\nExecStartPre=/bin/false\n/nectarlink-desktop");
        let result = set_for_session(dir.path(), dir.path(), true, sneaky, hyprland, &|a| manager.run(a));
        assert!(result.is_err());
        assert!(!session::unit_path(dir.path()).exists());
    }

    #[test]
    fn broken_markers_leave_the_file_alone() {
        let dir = tempfile::tempdir().unwrap();
        let conf = dir.path().join("sway/config");
        let manager = FakeManager::new(false, false);
        put(&conf, "set $mod Mod4\n");
        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), named("sway"), &|a| manager.run(a))
            .unwrap();
        // The user deletes the end line and adds their own config below.
        let edited = fs::read_to_string(&conf).unwrap().replace("# <<< NectarLink at login <<<\n", "")
            + "bindsym $mod+q kill\n";
        fs::write(&conf, &edited).unwrap();

        let on =
            set_for_session(dir.path(), dir.path(), true, Path::new(EXE), named("sway"), &|a| manager.run(a));
        assert!(on.is_err());
        assert_eq!(fs::read_to_string(&conf).unwrap(), edited);

        // Turning it off still removes the other ways, then says the file was left.
        set_in(dir.path(), true, Path::new(EXE)).unwrap();
        let off = set_for_session(dir.path(), dir.path(), false, Path::new(EXE), named("sway"), &|a| {
            manager.run(a)
        });
        assert!(off.is_err());
        assert!(!is_enabled_in(dir.path()));
        assert_eq!(fs::read_to_string(&conf).unwrap(), edited);
    }

    #[test]
    fn turning_it_on_keeps_other_sessions_blocks_and_off_removes_them_all() {
        let dir = tempfile::tempdir().unwrap();
        let (sway, i3) = (dir.path().join("sway/config"), dir.path().join("i3/config"));
        put(&sway, "set $mod Mod4\n");
        put(&i3, "set $mod Mod1\n");
        let manager = FakeManager::new(false, false);
        let on = |session: &'static str| {
            set_for_session(dir.path(), dir.path(), true, Path::new(EXE), named(session), &|a| {
                manager.run(a)
            })
            .unwrap();
        };

        on("sway");
        let sway_on = fs::read_to_string(&sway).unwrap();
        assert!(sway_on.contains("exec /usr/bin/nectarlink-desktop --minimized"));
        // The same account in i3, then GNOME: each adds its own way, and
        // sway's block stays for the next sway login.
        on("i3");
        assert!(
            fs::read_to_string(&i3).unwrap().contains("exec --no-startup-id /usr/bin/nectarlink-desktop")
        );
        on("GNOME");
        assert!(is_enabled_in(dir.path()));
        assert_eq!(fs::read_to_string(&sway).unwrap(), sway_on);
        assert!(fs::read_to_string(&i3).unwrap().contains("NectarLink at login"));

        // Turned off from KDE: every way goes.
        set_for_session(dir.path(), dir.path(), false, Path::new(EXE), named("KDE"), &|a| manager.run(a))
            .unwrap();
        assert_eq!(fs::read_to_string(&sway).unwrap(), "set $mod Mod4\n");
        assert_eq!(fs::read_to_string(&i3).unwrap(), "set $mod Mod1\n");
        assert!(!is_enabled_in(dir.path()));
    }

    #[test]
    fn other_sessions_ways_follow_the_app_when_it_moves() {
        let dir = tempfile::tempdir().unwrap();
        let sway = dir.path().join("sway/config");
        let niri = dir.path().join("niri/config.kdl");
        put(&sway, "set $mod Mod4\n");
        put(&niri, "binds {}\n");
        let old = Path::new("/home/u/Apps/Nectarlink-0.1.7.AppImage");
        let new = Path::new("/home/u/Apps/Nectarlink-0.1.8.AppImage");
        let off = FakeManager::new(false, false);
        set_for_session(dir.path(), dir.path(), true, old, named("sway"), &|a| off.run(a)).unwrap();
        set_for_session(dir.path(), dir.path(), true, old, named("niri"), &|a| off.run(a)).unwrap();
        let up = FakeManager::new(true, false);
        set_for_session(dir.path(), dir.path(), true, old, hyprland, &|a| up.run(a)).unwrap();
        // The user adds to sway's config below the block.
        let sway_old = fs::read_to_string(&sway).unwrap() + "bindsym $mod+q kill\n";
        fs::write(&sway, &sway_old).unwrap();

        // The new copy starts in GNOME.
        let gnome = FakeManager::new(true, false);
        set_for_session(dir.path(), dir.path(), true, new, named("GNOME"), &|a| gnome.run(a)).unwrap();
        let (old_s, new_s) = (old.to_str().unwrap(), new.to_str().unwrap());
        assert_eq!(fs::read_to_string(&sway).unwrap(), sway_old.replace(old_s, new_s));
        assert!(
            fs::read_to_string(&niri)
                .unwrap()
                .contains(&format!("spawn-at-startup \"{new_s}\" \"--minimized\""))
        );
        assert!(!fs::read_to_string(&niri).unwrap().contains(old_s));
        let unit = fs::read_to_string(session::unit_path(dir.path())).unwrap();
        assert!(unit.contains(&format!("ExecStart={new_s} --minimized\n")));
        assert!(gnome.ran("daemon-reload"));

        // Nothing moved: nothing is written and systemd isn't asked.
        let again = FakeManager::new(true, false);
        let before = fs::metadata(&sway).unwrap().modified().unwrap();
        set_for_session(dir.path(), dir.path(), true, new, named("GNOME"), &|a| again.run(a)).unwrap();
        assert!(again.calls.borrow().is_empty(), "{:?}", again.calls.borrow());
        assert_eq!(fs::metadata(&sway).unwrap().modified().unwrap(), before);

        // In a session that doesn't use it, the XDG entry follows too.
        let hypr = FakeManager::new(true, false);
        hypr.enabled.set(true);
        set_for_session(dir.path(), dir.path(), true, old, hyprland, &|a| hypr.run(a)).unwrap();
        let entry = fs::read_to_string(autostart_file_path_in(dir.path())).unwrap();
        assert!(entry.contains(&format!("Exec={}", command(old))));
    }

    #[test]
    fn a_broken_file_of_another_session_is_left_alone_when_turning_it_on() {
        let dir = tempfile::tempdir().unwrap();
        let sway = dir.path().join("sway/config");
        put(&sway, "set $mod Mod4\n");
        let manager = FakeManager::new(false, false);
        set_for_session(dir.path(), dir.path(), true, Path::new("/old/nl"), named("sway"), &|a| {
            manager.run(a)
        })
        .unwrap();
        let broken = fs::read_to_string(&sway).unwrap().replace("# <<< NectarLink at login <<<\n", "");
        fs::write(&sway, &broken).unwrap();

        // GNOME still gets its entry; sway's file isn't touched.
        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), named("GNOME"), &|a| manager.run(a))
            .unwrap();
        assert!(is_enabled_in(dir.path()));
        assert_eq!(fs::read_to_string(&sway).unwrap(), broken);
    }

    #[test]
    fn the_unit_s_link_goes_even_without_systemctl() {
        let dir = tempfile::tempdir().unwrap();
        let (unit, wants) = (session::unit_path(dir.path()), session::wants_path(dir.path()));
        put(&unit, "[Unit]\n");
        fs::create_dir_all(wants.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&unit, &wants).unwrap();
        let missing = |_: &[&str]| -> io::Result<(bool, String)> { Err(io::ErrorKind::NotFound.into()) };

        set_for_session(dir.path(), dir.path(), false, Path::new(EXE), named("sway"), &missing).unwrap();
        assert!(wants.symlink_metadata().is_err());
        assert!(!unit.exists());
    }

    /// Starting with no choice made, as an installed copy unless `installed` says not.
    fn by_default(
        dir: &Path,
        installed: bool,
        launcher: &Path,
        var: impl Fn(&str) -> Option<String>,
        manager: &FakeManager,
    ) -> bool {
        default_for_session(dir, dir, installed, launcher, var, &|a| manager.run(a)).unwrap()
    }

    #[test]
    fn by_default_a_desktop_gets_the_xdg_entry_and_shows_on() {
        let dir = tempfile::tempdir().unwrap();
        let manager = FakeManager::new(true, false);
        assert!(by_default(dir.path(), true, Path::new(EXE), named("KDE"), &manager));
        assert!(is_enabled_in(dir.path()));
        assert!(manager.calls.borrow().is_empty(), "{:?}", manager.calls.borrow());
        // A compositor whose session runs XDG entries too.
        let dir = tempfile::tempdir().unwrap();
        let manager = FakeManager::new(true, true);
        assert!(by_default(dir.path(), true, Path::new(EXE), hyprland, &manager));
        assert!(is_enabled_in(dir.path()));
        assert!(!session::unit_path(dir.path()).exists());
        // A copy run from its build folder doesn't start at login.
        assert!(!by_default(dir.path(), false, Path::new(EXE), named("KDE"), &manager));
        assert!(!is_enabled_in(dir.path()));
    }

    #[test]
    fn turned_off_in_the_desktops_own_settings_stays_off() {
        let dir = tempfile::tempdir().unwrap();
        let manager = FakeManager::new(true, false);
        let start = || by_default(dir.path(), true, Path::new(EXE), named("KDE"), &manager);
        let entry = autostart_file_path_in(dir.path());
        assert!(start());
        assert!(start(), "its own entry isn't a choice");

        // Switched off there: the entry stays as the desktop wrote it.
        let off = fs::read_to_string(&entry).unwrap() + "Hidden=true\n";
        fs::write(&entry, &off).unwrap();
        assert!(!start());
        assert_eq!(fs::read_to_string(&entry).unwrap(), off);
        follow_xdg(dir.path(), Path::new("/opt/moved/nectarlink-desktop")).unwrap();
        assert_eq!(fs::read_to_string(&entry).unwrap(), off);

        // Or removed there.
        fs::remove_file(&entry).unwrap();
        assert!(!start());
        assert!(!entry.exists());

        // The app's own switch turns it on again; off and on again is no removal.
        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), named("KDE"), &|a| manager.run(a))
            .unwrap();
        assert!(!turned_off_in(dir.path()));
        set_for_session(dir.path(), dir.path(), false, Path::new(EXE), named("KDE"), &|a| manager.run(a))
            .unwrap();
        assert!(!turned_off_in(dir.path()));
    }

    #[test]
    fn by_default_a_compositor_with_systemd_gets_no_unit_until_the_switch_is_turned_on() {
        let dir = tempfile::tempdir().unwrap();
        let manager = FakeManager::new(true, false);
        assert!(!by_default(dir.path(), true, Path::new(EXE), hyprland, &manager));
        assert!(!session::unit_path(dir.path()).exists());
        assert!(!is_enabled_in(dir.path()));
        assert!(!manager.ran("enable nectarlink-autostart.service"));

        // Turned on by the user: the unit, as before.
        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), hyprland, &|a| manager.run(a)).unwrap();
        assert!(session::unit_path(dir.path()).is_file());
        // A link like the one `systemctl enable` makes.
        let wants = session::wants_path(dir.path());
        fs::create_dir_all(wants.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(session::unit_path(dir.path()), &wants).unwrap();

        // A unit already there (an earlier build's) shows on, and is left as it is.
        let unit = fs::read_to_string(session::unit_path(dir.path())).unwrap();
        let moved = Path::new("/opt/nectarlink/nectarlink-desktop");
        let again = FakeManager::new(true, false);
        assert!(by_default(dir.path(), true, moved, hyprland, &again));
        assert_eq!(fs::read_to_string(session::unit_path(dir.path())).unwrap(), unit);
        assert!(!again.ran("daemon-reload"));
    }

    #[test]
    fn by_default_a_compositor_s_config_is_not_touched() {
        let dir = tempfile::tempdir().unwrap();
        let conf = dir.path().join("sway/config");
        put(&conf, "set $mod Mod4\n");
        let manager = FakeManager::new(false, false);
        assert!(!by_default(dir.path(), true, Path::new(EXE), named("sway"), &manager));
        assert_eq!(fs::read_to_string(&conf).unwrap(), "set $mod Mod4\n");
        assert!(!is_enabled_in(dir.path()));
        // No config either: still off, and no entry nothing would run.
        let bare = tempfile::tempdir().unwrap();
        assert!(!by_default(bare.path(), true, Path::new(EXE), named("sway"), &manager));
        assert!(!is_enabled_in(bare.path()));

        // Turned on by the user: the block, as before.
        set_for_session(dir.path(), dir.path(), true, Path::new(EXE), named("sway"), &|a| manager.run(a))
            .unwrap();
        let on = fs::read_to_string(&conf).unwrap();
        assert!(on.contains("exec /usr/bin/nectarlink-desktop --minimized"));

        // A block already there shows on and stays, even for a copy that
        // moved or one run from its build folder.
        assert!(by_default(
            dir.path(),
            true,
            Path::new("/opt/nl/nectarlink-desktop"),
            named("sway"),
            &manager
        ));
        assert!(by_default(dir.path(), false, Path::new("/src/target/debug/nl"), named("sway"), &manager));
        assert_eq!(fs::read_to_string(&conf).unwrap(), on);

        // Turning it off takes it out, as before.
        set_for_session(dir.path(), dir.path(), false, Path::new(EXE), named("sway"), &|a| manager.run(a))
            .unwrap();
        assert_eq!(fs::read_to_string(&conf).unwrap(), "set $mod Mod4\n");
        assert!(!by_default(dir.path(), true, Path::new(EXE), named("sway"), &manager));
    }

    #[test]
    fn by_default_other_sessions_ways_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let sway = dir.path().join("sway/config");
        put(&sway, "set $mod Mod4\n");
        let off = FakeManager::new(false, false);
        let old = Path::new("/home/u/Apps/Nectarlink-0.1.7.AppImage");
        set_for_session(dir.path(), dir.path(), true, old, named("sway"), &|a| off.run(a)).unwrap();
        let block = fs::read_to_string(&sway).unwrap();

        // A new copy in GNOME with no choice made: its own entry, nothing else.
        let new = Path::new("/home/u/Apps/Nectarlink-0.1.8.AppImage");
        assert!(by_default(dir.path(), true, new, named("GNOME"), &off));
        assert_eq!(fs::read_to_string(&sway).unwrap(), block);
        let entry = fs::read_to_string(autostart_file_path_in(dir.path())).unwrap();
        assert!(entry.contains(&format!("Exec={}", command(new))));
    }

    #[test]
    fn by_default_an_existing_entry_follows_the_app_where_it_doesn_t_run() {
        let dir = tempfile::tempdir().unwrap();
        let old = Path::new("/home/u/Apps/Nectarlink-0.1.7.AppImage");
        let new = Path::new("/home/u/Apps/Nectarlink-0.1.8.AppImage");
        set_in(dir.path(), true, old).unwrap();
        let manager = FakeManager::new(true, false);
        // Hyprland doesn't run it, so the switch shows off; the entry still
        // points at the app for the desktop that does.
        assert!(!by_default(dir.path(), true, new, hyprland, &manager));
        let entry = fs::read_to_string(autostart_file_path_in(dir.path())).unwrap();
        assert!(entry.contains(&format!("Exec={}", command(new))));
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

    /// A Nix package `hash` in the store under `root`: its program, as it runs.
    fn nix_package(root: &Path, hash: &str) -> PathBuf {
        let bin = root.join("nix/store").join(hash).join("bin");
        let exe = bin.join(".nectarlink-desktop-wrapped");
        put(&exe, "");
        put(&bin.join("nectarlink-desktop"), &script_for(&exe));
        exe
    }

    /// Makes the package `exe` is in the one whose programs `profile` has.
    fn nix_install(profile: &Path, exe: &Path) {
        fs::create_dir_all(profile).unwrap();
        let _ = fs::remove_file(profile.join("bin"));
        std::os::unix::fs::symlink(exe.parent().unwrap(), profile.join("bin")).unwrap();
    }

    #[test]
    fn a_nix_copy_starts_through_its_profile_after_an_update_too() {
        let root = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(root.path()).unwrap();
        let store = root.join("nix/store");
        let old = nix_package(&root, "aaa-nectarlink-0.1.7");
        let new = nix_package(&root, "bbb-nectarlink-0.1.8");
        let (user, system) = (root.join("home/user/.nix-profile"), root.join("run/current-system/sw"));
        let profiles = [user.clone(), system.clone()];

        // `nix run`: in no profile, so not installed.
        assert_eq!(nix_launcher_in(&old, &store, &profiles), None);

        nix_install(&system, &old);
        let through = system.join("bin/nectarlink-desktop");
        assert_eq!(nix_launcher_in(&old, &store, &profiles), Some(through.clone()));
        // Updated: the entry's path is the same, and starts the new one. The
        // old copy, still running, doesn't write its own place into it.
        nix_install(&system, &new);
        assert_eq!(nix_launcher_in(&new, &store, &profiles), Some(through.clone()));
        assert_eq!(nix_launcher_in(&old, &store, &profiles), Some(through.clone()));
        assert!(starts(&through, &new));
        // The user's own profile comes before the system's.
        nix_install(&user, &new);
        assert_eq!(nix_launcher_in(&new, &store, &profiles), Some(user.join("bin/nectarlink-desktop")));

        // A build folder isn't the installed copy, whatever the profiles have.
        let build = root.join("src/target/release/nectarlink-desktop");
        put(&build, "");
        assert_eq!(nix_launcher_in(&build, &store, &profiles), None);
    }

    #[test]
    fn nix_profiles_start_with_the_users_own() {
        let listed = "/run/current-system/sw /etc/profiles/per-user/user relative /home/user/.nix-profile";
        let found = nix_profiles(Some(listed.to_owned()), None, None);
        assert_eq!(
            found[..3],
            [
                PathBuf::from("/home/user/.nix-profile"),
                PathBuf::from("/etc/profiles/per-user/user"),
                PathBuf::from("/run/current-system/sw"),
            ]
        );
        let usual = nix_profiles(None, Some("/home/user".into()), Some("/home/user/.local/state".into()));
        for profile in [
            "/etc/profiles/per-user/user",
            "/home/user/.nix-profile",
            "/home/user/.local/state/nix/profile",
            "/run/current-system/sw",
        ] {
            assert!(usual.contains(&PathBuf::from(profile)), "{profile}");
        }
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
        !says_off(&contents)
    }
}
