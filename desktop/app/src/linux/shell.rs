// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Opening URLs, files, folders, and power actions (lock, sleep) on Linux via
//! XDG Desktop Portals, `org.freedesktop.FileManager1`, `xdg-open`, `loginctl`, and `systemctl`.

#![allow(unsafe_code)]

use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

const ALLOWED_URL_SCHEMES: &[&str] = &["http", "https", "mailto", "tel", "sms", "mms", "geo", "nectarlink"];

/// How long the portal or the file manager has to take something to open: long
/// enough for a file manager that starts cold, or it would open twice.
const OPEN_WITHIN: std::time::Duration = std::time::Duration::from_secs(15);

/// Spawns `cmd` with null stdio and reaps the child in a background thread so
/// terminated subprocesses never remain as `<defunct>` zombies.
fn spawn_and_reap(mut cmd: Command) -> std::io::Result<()> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    let _ = std::thread::Builder::new().name("child-reaper".into()).spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

pub(crate) fn spawn_detached(program: &str, args: &[&str]) -> Result<(), String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    spawn_and_reap(cmd).map_err(|e| format!("{program}: {e}"))
}

/// Opens the first of `programs` that starts here; whether one did. One that
/// ends with an error right away (a settings page this version doesn't have)
/// didn't.
pub(crate) fn open_first(programs: &[(&str, &[&str])]) -> bool {
    programs.iter().any(|(program, args)| {
        let started = Command::new(program)
            .args(*args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = started else { return false };
        for _ in 0..10 {
            match child.try_wait() {
                Ok(Some(status)) => return status.success(),
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
                Err(_) => return false,
            }
        }
        let _ = std::thread::Builder::new().name("child-reaper".into()).spawn(move || {
            let _ = child.wait();
        });
        true
    })
}

/// Validates that `url` uses an allowed scheme (`http`, `https`, `mailto`, `tel`,
/// `sms`, `mms`, `geo`, `nectarlink`), does not begin with `-`, and contains no
/// control or whitespace characters.
fn validate_url(url: &str) -> Result<&str, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("empty URL".into());
    }
    if trimmed.starts_with('-') {
        return Err("URL must not start with '-'".into());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("URL contains invalid whitespace or control characters".into());
    }
    let Some((scheme, rest)) = trimmed.split_once(':') else {
        return Err("missing URL scheme".into());
    };
    let scheme_lower = scheme.to_ascii_lowercase();
    if !ALLOWED_URL_SCHEMES.contains(&scheme_lower.as_str()) {
        return Err(format!("unsupported URL scheme: {scheme}"));
    }
    if rest.is_empty() {
        return Err("empty URL target".into());
    }
    if (scheme_lower == "http" || scheme_lower == "https") && (!rest.starts_with("//") || rest.len() <= 2) {
        return Err("http/https URL must include a host".into());
    }
    Ok(trimmed)
}

/// Opens a validated URL (`http`, `https`, `mailto`, `tel`, `sms`, `mms`, `geo`,
/// `nectarlink`) via `org.freedesktop.portal.OpenURI` over D-Bus first so the
/// URL is not exposed in process command-line arguments, falling back to
/// `gio open` / `xdg-open`.
pub fn open_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    let validated = validate_url(trimmed)?;

    if !cfg!(test)
        && super::non_tokio(|| {
            let Ok(conn) = super::session_bus_within(OPEN_WITHIN) else {
                return false;
            };
            if !super::dbus_name_has_owner(&conn, "org.freedesktop.portal.Desktop") {
                return false;
            }
            let options: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
            conn.call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.OpenURI"),
                "OpenURI",
                &("", validated, &options),
            )
            .is_ok()
        })
    {
        return Ok(());
    }

    if Command::new("gio")
        .args(["open", "--", validated])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
    {
        return Ok(());
    }

    spawn_detached("xdg-open", &[validated])
}

fn mailto_uri(email: &str) -> Result<String, String> {
    let trimmed = email.trim();
    let addr =
        trimmed.get(..7).filter(|p| p.eq_ignore_ascii_case("mailto:")).map_or(trimmed, |_| &trimmed[7..]);
    let lower = addr.to_ascii_lowercase();
    if addr.is_empty()
        || addr.starts_with('-')
        || !addr.contains('@')
        || addr.contains(['?', '&'])
        || addr.chars().any(|c| c.is_whitespace() || c.is_control())
        || lower.contains("%0a")
        || lower.contains("%0d")
    {
        return Err("invalid email address".into());
    }
    Ok(format!("mailto:{addr}"))
}

/// Opens the default mail client for an email address (`mailto:<email>`).
pub fn open_mailto(email: &str) -> Result<(), String> {
    let uri = mailto_uri(email)?;
    open_url(&uri)
}

/// Opens a street address in OpenStreetMap in the default browser.
pub fn open_maps(address: &str) -> Result<(), String> {
    let trimmed = address.trim();
    if trimmed.is_empty() {
        return Err("empty address".into());
    }
    open_url(&nectarlink_core::maps_web_url(trimmed))
}

/// Percent-encodes a filesystem path for use in `file://` URIs and FreeDesktop
/// `.trashinfo` `Path=` entries (preserving `/` and unreserved URI bytes).
pub(crate) fn percent_encode_path(path: &Path) -> String {
    #[cfg(unix)]
    let bytes: &[u8] = std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str());
    #[cfg(not(unix))]
    let owned = path.to_string_lossy().into_owned().into_bytes();
    #[cfg(not(unix))]
    let bytes: &[u8] = &owned;

    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    out
}

/// Formats `path` as a properly percent-encoded `file://` URI.
pub(crate) fn format_file_uri(path: &Path) -> String {
    let encoded = percent_encode_path(path);
    if encoded.starts_with('/') { format!("file://{encoded}") } else { format!("file:///{encoded}") }
}

/// Opens a file with the user's default application via
/// `org.freedesktop.portal.OpenURI.OpenFile` (passing a file descriptor so the
/// path is not exposed on a subprocess command line), falling back to `xdg-open`.
pub fn open_file(path: &Path) -> Result<(), String> {
    let path_str = path.to_string_lossy();
    if path_str.is_empty() || path_str.starts_with('-') {
        return Err("invalid file path".into());
    }

    if !cfg!(test)
        && let Ok(file) = fs::File::open(path)
        && super::non_tokio(|| {
            let Ok(conn) = super::session_bus_within(OPEN_WITHIN) else {
                return false;
            };
            if !super::dbus_name_has_owner(&conn, "org.freedesktop.portal.Desktop") {
                return false;
            }
            let options: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
            conn.call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.OpenURI"),
                "OpenFile",
                &("", zbus::zvariant::Fd::from(&file), &options),
            )
            .is_ok()
        })
    {
        return Ok(());
    }

    spawn_detached("xdg-open", &[&path_str])
}

/// Opens a directory in the file manager via `org.freedesktop.FileManager1.ShowFolders`
/// or `org.freedesktop.portal.OpenURI.OpenDirectory` first, falling back to `xdg-open`.
pub fn open_folder(path: &Path) -> Result<(), String> {
    let path_str = path.to_string_lossy();
    if path_str.is_empty() || path_str.starts_with('-') {
        return Err("invalid folder path".into());
    }

    let abs = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let folder_uri = format_file_uri(&abs);

    if !cfg!(test)
        && super::non_tokio(|| {
            let Ok(conn) = super::session_bus_within(OPEN_WITHIN) else {
                return false;
            };
            if super::dbus_name_has_owner(&conn, "org.freedesktop.FileManager1")
                && conn
                    .call_method(
                        Some("org.freedesktop.FileManager1"),
                        "/org/freedesktop/FileManager1",
                        Some("org.freedesktop.FileManager1"),
                        "ShowFolders",
                        &(vec![folder_uri.as_str()], ""),
                    )
                    .is_ok()
            {
                return true;
            }

            if super::dbus_name_has_owner(&conn, "org.freedesktop.portal.Desktop")
                && let Ok(dir_file) = fs::File::open(&abs)
            {
                let options: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
                if conn
                    .call_method(
                        Some("org.freedesktop.portal.Desktop"),
                        "/org/freedesktop/portal/desktop",
                        Some("org.freedesktop.portal.OpenURI"),
                        "OpenDirectory",
                        &("", zbus::zvariant::Fd::from(&dir_file), &options),
                    )
                    .is_ok()
                {
                    return true;
                }
            }
            false
        })
    {
        return Ok(());
    }

    spawn_detached("xdg-open", &[&path_str])
}

/// Reveals and selects `path` in the file manager via `org.freedesktop.FileManager1.ShowItems`,
/// falling back to opening the parent directory with [`open_folder`].
pub fn select_in_explorer(path: &Path) -> Result<(), String> {
    let abs = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let folder = abs.parent().unwrap_or(&abs).to_path_buf();
    select_in_folder(&folder, &[abs.as_path()])
}

/// Opens `folder` in the file manager with `files` selected, through
/// `org.freedesktop.FileManager1.ShowItems`, or just opens `folder` with
/// [`open_folder`] when no file manager offers it (#1342).
pub fn select_in_folder(folder: &Path, files: &[&Path]) -> Result<(), String> {
    let all: Vec<String> = files
        .iter()
        .map(|file| format_file_uri(&fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf())))
        .collect();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let uris = items_to_show(all, &desktop);
    if !uris.is_empty()
        && !cfg!(test)
        && super::non_tokio(|| {
            let Ok(conn) = super::session_bus_within(OPEN_WITHIN) else {
                return false;
            };
            let items: Vec<&str> = uris.iter().map(String::as_str).collect();
            super::dbus_name_has_owner(&conn, "org.freedesktop.FileManager1")
                && conn
                    .call_method(
                        Some("org.freedesktop.FileManager1"),
                        "/org/freedesktop/FileManager1",
                        Some("org.freedesktop.FileManager1"),
                        "ShowItems",
                        &(items, ""),
                    )
                    .is_ok()
        })
    {
        return Ok(());
    }
    open_folder(folder)
}

/// The files to hand to `ShowItems`. GNOME's Files opens a window for every item
/// it's given, so there it gets only the first, which opens the folder once with that
/// file selected (#1342). Other file managers select them all in one window.
fn items_to_show(mut uris: Vec<String>, desktop: &str) -> Vec<String> {
    let gnome = desktop.split(':').any(|d| d.eq_ignore_ascii_case("gnome"));
    if gnome {
        uris.truncate(1);
    }
    uris
}

fn split_args(arguments: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for ch in arguments.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Runs `program` to its end within a few seconds; its own words on failure.
fn run_to_end(program: &str, args: &[&str]) -> Result<(), String> {
    match super::run_cmd_timeout(program, args, std::time::Duration::from_secs(5)) {
        Some(out) if out.status.success() => Ok(()),
        Some(out) => Err(format!(
            "{program} exited with {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        )),
        None => Err(format!("{program} didn't run or didn't finish")),
    }
}

/// Locks the current user session (`loginctl lock-session` or
/// `xdg-screensaver lock`), and checks that it did: logind only passes the
/// wish on, and a plain sway or Hyprland may have nothing that listens. Some
/// lockers never tell logind, so the answer then is that nobody confirmed it.
pub fn lock() -> Result<(), String> {
    let mut logind = || run_to_end("loginctl", &["lock-session"]);
    let mut screensaver = || run_to_end("xdg-screensaver", &["lock"]);
    let mut ways: [crate::lock_check::LockWay; 2] =
        [("logind", &mut logind), ("xdg-screensaver", &mut screensaver)];
    crate::lock_check::lock_and_check(
        &mut ways,
        "it stayed unlocked",
        super::session_lock_state,
        std::thread::sleep,
    )
    .map_err(|error| {
        tracing::warn!(%error, "this desktop didn't confirm that it locked");
        "This desktop didn't confirm that it locked".to_owned()
    })
}

/// Asks logind for a power action through `systemctl`. A refusal (someone else
/// signed in, a program that holds it back, no room to hibernate) comes back
/// in a moment and is passed on; no answer by then means it's under way.
fn power(action: &str) -> Result<(), String> {
    let mut child = Command::new("systemctl")
        .arg(action)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("systemctl: {e}"))?;
    let mut errors = child.stderr.take();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(errors) = errors.as_mut() {
            let _ = std::io::Read::read_to_string(errors, &mut text);
        }
        let _ = sender.send((child.wait(), text));
    });
    match receiver.recv_timeout(std::time::Duration::from_secs(3)) {
        Ok((Ok(status), _)) if status.success() => Ok(()),
        Ok((Ok(status), text)) if text.trim().is_empty() => Err(format!("systemctl {action}: {status}")),
        Ok((Ok(_), text)) => Err(text.trim().to_owned()),
        Ok((Err(e), _)) => Err(e.to_string()),
        Err(_) => Ok(()),
    }
}

/// Suspends the system (`systemctl suspend`).
pub fn sleep() -> Result<(), String> {
    power("suspend")
}

/// Shuts the system down (`systemctl poweroff`, D372); logind may still
/// ask when other sessions are signed in.
pub fn shutdown() -> Result<(), String> {
    power("poweroff")
}

/// Restarts the system (`systemctl reboot`, #490); logind may still ask
/// when other sessions are signed in.
pub fn restart() -> Result<(), String> {
    power("reboot")
}

/// Hibernates the system (`systemctl hibernate`, #355).
pub fn hibernate() -> Result<(), String> {
    power("hibernate")
}

/// How this session turns its screens off and leaves the rest running. Each
/// way turns them back on with the mouse or keyboard; sessions whose own
/// command leaves the screens off until told otherwise (sway, Hyprland) get
/// none, so a phone never leaves a PC dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScreenOff {
    /// niri: `niri msg action power-off-monitors`.
    Niri,
    /// An X11 session: `xset dpms force off`.
    Xset,
    /// KDE Plasma on Wayland: `kscreen-doctor --dpms off`.
    KscreenDoctor,
    /// GNOME on Wayland: Mutter's `PowerSaveMode` set to off.
    Mutter,
}

/// What a session says about itself, for [`pick_screen_off`].
struct Session<'a> {
    /// `NIRI_SOCKET` is set.
    niri: bool,
    /// `WAYLAND_DISPLAY` is set.
    wayland: bool,
    /// `DISPLAY` is set.
    x11: bool,
    /// `XDG_CURRENT_DESKTOP`, lowercased.
    desktop: &'a str,
}

/// The way to turn this session's screens off, if there is one: `on_path`
/// says whether a program is installed, `mutter` whether GNOME's display
/// service is on the session bus.
fn pick_screen_off(
    session: &Session<'_>,
    on_path: impl Fn(&str) -> bool,
    mutter: impl FnOnce() -> bool,
) -> Option<ScreenOff> {
    if session.niri && on_path("niri") {
        Some(ScreenOff::Niri)
    } else if !session.wayland && session.x11 && on_path("xset") {
        Some(ScreenOff::Xset)
    } else if session.wayland && session.desktop.contains("kde") && on_path("kscreen-doctor") {
        Some(ScreenOff::KscreenDoctor)
    } else if session.wayland && session.desktop.contains("gnome") && mutter() {
        Some(ScreenOff::Mutter)
    } else {
        None
    }
}

/// Whether `program` is an executable file in a `PATH` directory.
fn on_path(program: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| {
            fs::metadata(dir.join(program))
                .is_ok_and(|m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
        })
    })
}

const MUTTER_DISPLAY_CONFIG: &str = "org.gnome.Mutter.DisplayConfig";

/// This session's way to turn its screens off, looked up once: the session
/// doesn't change while the app runs.
fn screen_off_way() -> Option<ScreenOff> {
    static WAY: std::sync::OnceLock<Option<ScreenOff>> = std::sync::OnceLock::new();
    *WAY.get_or_init(|| {
        let set = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_ascii_lowercase();
        let session = Session {
            niri: set("NIRI_SOCKET"),
            wayland: set("WAYLAND_DISPLAY"),
            x11: set("DISPLAY"),
            desktop: &desktop,
        };
        let mutter = || {
            super::non_tokio(|| {
                super::session_bus()
                    .is_ok_and(|conn| super::dbus_name_has_owner(&conn, MUTTER_DISPLAY_CONFIG))
            })
        };
        let way = pick_screen_off(&session, on_path, mutter);
        tracing::debug!(?way, "how this session turns its screens off");
        way
    })
}

/// Whether this session can turn its screens off on a phone's request.
pub fn can_screen_off() -> bool {
    screen_off_way().is_some()
}

/// Turns the screens off and leaves the rest running; the mouse or keyboard
/// turns them back on.
pub fn screen_off() -> Result<(), String> {
    let run = run_to_end;
    match screen_off_way() {
        Some(ScreenOff::Niri) => run("niri", &["msg", "action", "power-off-monitors"]),
        Some(ScreenOff::Xset) => run("xset", &["dpms", "force", "off"]),
        Some(ScreenOff::KscreenDoctor) => run("kscreen-doctor", &["--dpms", "off"]),
        Some(ScreenOff::Mutter) => super::non_tokio(|| {
            let conn = super::session_bus().map_err(|e| e.to_string())?;
            // 3 is "off" (0 on, 1 standby, 2 suspend).
            conn.call_method(
                Some(MUTTER_DISPLAY_CONFIG),
                "/org/gnome/Mutter/DisplayConfig",
                Some("org.freedesktop.DBus.Properties"),
                "Set",
                &(MUTTER_DISPLAY_CONFIG, "PowerSaveMode", zbus::zvariant::Value::from(3i32)),
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
        }),
        None => Err("this session can't turn its screens off".into()),
    }
}

/// Whether logind says the system can hibernate (swap big enough, allowed).
pub fn can_hibernate() -> bool {
    super::non_tokio(|| {
        let ask = || -> zbus::Result<String> {
            let conn = super::system_bus()?;
            let manager = zbus::blocking::Proxy::new(
                &conn,
                "org.freedesktop.login1",
                "/org/freedesktop/login1",
                "org.freedesktop.login1.Manager",
            )?;
            manager.call("CanHibernate", &())
        };
        ask().is_ok_and(|answer| answer == "yes")
    })
}

fn decode_file_uri(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let path_part =
        rest.strip_prefix("localhost/").map(|s| format!("/{s}")).unwrap_or_else(|| rest.to_owned());
    let bytes = path_part.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16)?;
            let lo = (bytes[i + 2] as char).to_digit(16)?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
    }
    #[cfg(not(unix))]
    {
        String::from_utf8(out).ok().map(PathBuf::from)
    }
}

fn screenshot_via_portal(save_path: &Path) -> Result<bool, String> {
    let Ok(conn) = zbus::blocking::connection::Builder::session()
        .and_then(|b| b.method_timeout(std::time::Duration::from_secs(5)).build())
    else {
        return Ok(false);
    };
    let Some(mut iter) = super::portal_responses(&conn) else {
        return Ok(false);
    };

    let mut options: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
    options.insert("interactive", zbus::zvariant::Value::Bool(false));

    let Ok(reply) = conn.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.Screenshot"),
        "Screenshot",
        &("", &options),
    ) else {
        return Ok(false);
    };

    let Some((code, results)) = super::portal_response(&conn, &mut iter, &reply) else {
        return Err(CAPTURE_STOPPED.into());
    };
    if code == 1 {
        return Err(CAPTURE_STOPPED.into());
    }
    if code == 0
        && let Some(uri_val) = results.get("uri")
        && let Ok(uri_str) = <&str>::try_from(uri_val)
        && let Some(src_path) = decode_file_uri(uri_str)
        && src_path.is_file()
    {
        if src_path == save_path {
            return Ok(true);
        }
        if fs::copy(&src_path, save_path).is_ok() {
            let _ = fs::remove_file(&src_path);
            return Ok(true);
        }
    }
    Ok(false)
}

const CAPTURE_STOPPED: &str = "screenshot cancelled or timed out";

/// Captures a screenshot to `save_path` using `org.freedesktop.portal.Screenshot`,
/// `grim`, `gnome-screenshot`, `spectacle`, or ImageMagick `import`, and verifies
/// that `save_path` exists and is non-empty.
pub fn take_screenshot_to(save_path: &Path) -> Result<(), String> {
    if let Some(parent) = save_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    let check_saved = || save_path.exists() && save_path.metadata().is_ok_and(|m| m.len() > 0);

    if super::non_tokio(|| screenshot_via_portal(save_path))? && check_saved() {
        return Ok(());
    }

    let dest = save_path.to_string_lossy();
    let cli_candidates: &[(&str, &[&str])] = &[
        ("grim", &[&dest]),
        ("gnome-screenshot", &["-f", &dest]),
        ("spectacle", &["-b", "-n", "-o", &dest]),
        ("import", &["-window", "root", &dest]),
    ];

    for (prog, args) in cli_candidates {
        if super::run_cmd_timeout(prog, args, std::time::Duration::from_secs(10))
            .is_some_and(|out| out.status.success())
            && check_saved()
        {
            return Ok(());
        }
    }

    Err("failed to capture screenshot".into())
}

/// Captures a screenshot to the user's Pictures directory (or temporary directory),
/// falling back to interactive screenshot utilities or the `Print` key.
pub fn take_screenshot() -> Result<(), String> {
    let dir = dirs::picture_dir().or_else(dirs::home_dir).unwrap_or_else(std::env::temp_dir);
    let stamp = format_deletion_date(SystemTime::now()).replace(':', "-");
    let save_path = dir.join(format!("Screenshot_{stamp}.png"));
    match take_screenshot_to(&save_path) {
        Ok(()) => return Ok(()),
        Err(reason) if reason == CAPTURE_STOPPED => return Err(reason),
        Err(_) => {}
    }

    let candidates: &[(&str, &[&str])] = &[
        ("spectacle", &[]),
        ("gnome-screenshot", &["-i"]),
        ("flameshot", &["gui"]),
        ("xfce4-screenshooter", &["-r"]),
    ];
    for (prog, args) in candidates {
        if spawn_detached(prog, args).is_ok() {
            return Ok(());
        }
    }
    super::input::press_key("print", &[]);
    Ok(())
}

/// Strips FreeDesktop `.desktop` `Exec=` field codes (`%f`, `%F`, `%u`, `%U`,
/// `%i`, `%c`, `%k`, etc.) even when embedded in an argument (e.g. `--url=%u`),
/// and unescapes `%%` to `%`.
fn strip_desktop_field_codes(token: &str) -> String {
    let mut out = String::with_capacity(token.len());
    let mut chars = token.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '%' {
            match chars.peek().copied() {
                Some('%') => {
                    chars.next();
                    out.push('%');
                }
                Some('f' | 'F' | 'u' | 'U' | 'i' | 'c' | 'k' | 'd' | 'D' | 'n' | 'N' | 'v' | 'm') => {
                    chars.next();
                }
                Some(_) | None => {
                    out.push('%');
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Parses the `[Desktop Entry]` `Exec=` command from a `.desktop` file and strips
/// freedesktop field codes (`%f`, `%F`, `%u`, `%U`, `%i`, `%c`, `%k`, `%%`).
pub(crate) fn parse_desktop_exec(contents: &str) -> Option<(String, Vec<String>)> {
    let mut in_desktop_entry = false;
    for raw_line in contents.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        if let Some(rest) = line.strip_prefix("Exec=") {
            let tokens = split_args(rest.trim());
            let mut filtered: Vec<String> = Vec::new();
            for tok in tokens {
                let cleaned = strip_desktop_field_codes(&tok);
                if !cleaned.is_empty() {
                    filtered.push(cleaned);
                }
            }
            let mut iter = filtered.into_iter();
            let program = iter.next()?;
            let args: Vec<String> = iter.collect();
            return Some((program, args));
        }
    }
    None
}

/// Searches standard XDG application directories (`~/.local/share/applications`,
/// `/usr/local/share/applications`, `/usr/share/applications`, `/var/lib/flatpak/exports/share/applications`)
/// for a `.desktop` file by filename.
fn find_desktop_file(desktop_name: &str) -> Option<PathBuf> {
    let mut dirs_to_check = Vec::new();
    if let Some(data_local) = dirs::data_local_dir() {
        dirs_to_check.push(data_local.join("applications"));
    }
    dirs_to_check.push(PathBuf::from("/usr/local/share/applications"));
    dirs_to_check.push(PathBuf::from("/usr/share/applications"));
    dirs_to_check.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
    for dir in dirs_to_check {
        let candidate = dir.join(desktop_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Launches an application, `.desktop` launcher, `.AppImage`, or executable binary.
pub fn launch_app(path: &Path) -> Result<(), String> {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty application path".into());
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with(".desktop") {
        // Resolve the .desktop file path if it exists directly or in XDG applications directories.
        let resolved = if path.is_file() { Some(path.to_path_buf()) } else { find_desktop_file(trimmed) };

        if let Some(ref desktop_path) = resolved {
            // 1. Try `gio launch <path.desktop>` and check its exit status.
            if Command::new("gio")
                .args(["launch", &desktop_path.to_string_lossy()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
            {
                return Ok(());
            }

            // 2. Parse `[Desktop Entry]` `Exec=` directly and spawn the target binary.
            if let Ok(contents) = fs::read_to_string(desktop_path)
                && let Some((prog, args)) = parse_desktop_exec(&contents)
            {
                let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
                if spawn_detached(&prog, &arg_refs).is_ok() {
                    return Ok(());
                }
            }
        }

        // 3. Try `gtk-launch <desktop-id>` using the file stem / filename.
        if let Some(file_name) = path.file_name().and_then(|n| n.to_str())
            && spawn_detached("gtk-launch", &[file_name]).is_ok()
        {
            return Ok(());
        }
        return Err(format!("could not launch desktop entry {trimmed}"));
    }

    if path.is_file() && spawn_and_reap(Command::new(path)).is_ok() {
        return Ok(());
    }

    open_file(path)
}

/// Runs a shell command (`sh -c <command>`) detached in the background.
pub fn run_command(command: &str) -> Result<(), String> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err("empty command".into());
    }
    spawn_detached("sh", &["-c", trimmed])
}

/// Formats `now` as local `YYYY-MM-DDTHH:MM:SS` via `libc::localtime_r` as
/// required by the FreeDesktop.org Trash 1.0 specification.
pub(crate) fn format_deletion_date(now: SystemTime) -> String {
    let secs = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let time_t = secs as libc::time_t;
    // SAFETY: `libc::tm` is a plain C struct of integers and a pointer; zero-initialization
    // is valid before passing `&mut tm` to `localtime_r`.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: `time_t` and `tm` are valid stack pointers; `localtime_r` is thread-safe.
    let res = unsafe { libc::localtime_r(&time_t, &mut tm) };
    if res.is_null() {
        return "1970-01-01T00:00:00".to_owned();
    }
    let year = tm.tm_year + 1900;
    let month = (tm.tm_mon + 1).clamp(1, 12);
    let day = tm.tm_mday.clamp(1, 31);
    let hour = tm.tm_hour.clamp(0, 23);
    let min = tm.tm_min.clamp(0, 59);
    let sec = tm.tm_sec.clamp(0, 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}")
}

/// Formats the contents of a FreeDesktop.org `.trashinfo` file with a
/// percent-encoded `Path=` and `DeletionDate=`.
pub(crate) fn format_trashinfo(original_path: &Path, deletion_date: &str) -> String {
    format!("[Trash Info]\nPath={}\nDeletionDate={}\n", percent_encode_path(original_path), deletion_date)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else if file_type.is_symlink() {
            let link_target = fs::read_link(&src_path)?;
            #[cfg(unix)]
            std::os::unix::fs::symlink(&link_target, &dst_path)?;
        } else {
            fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

fn move_across_filesystems(src: &Path, dst: &Path) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.is_dir() {
        if let Err(e) = copy_dir_recursive(src, dst) {
            let _ = fs::remove_dir_all(dst);
            return Err(e);
        }
        fs::remove_dir_all(src)
    } else if meta.file_type().is_symlink() {
        let link_target = fs::read_link(src)?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(&link_target, dst)?;
        if let Err(e) = fs::remove_file(src) {
            let _ = fs::remove_file(dst);
            return Err(e);
        }
        Ok(())
    } else {
        if let Err(e) = fs::copy(src, dst) {
            let _ = fs::remove_file(dst);
            return Err(e);
        }
        if let Err(e) = fs::remove_file(src) {
            let _ = fs::remove_file(dst);
            return Err(e);
        }
        Ok(())
    }
}

/// Moves `path` to the FreeDesktop Trash (`~/.local/share/Trash/files/` + `.trashinfo`).
pub fn recycle_file(path: &Path) -> Result<(), crate::folder_sync::NotRecycled> {
    let data_dir = dirs::data_local_dir().ok_or_else(|| "no XDG_DATA_HOME directory".to_owned())?;
    recycle_file_in(&data_dir.join("Trash"), path).map_err(Into::into)
}

fn recycle_file_in(trash_dir: &Path, path: &Path) -> Result<(), String> {
    if path.symlink_metadata().is_err() {
        return Err(format!("{} does not exist", path.display()));
    }
    let abs = match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => {
            let canon_parent = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
            canon_parent.join(name)
        }
        _ => fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()),
    };

    let files_dir = trash_dir.join("files");
    let info_dir = trash_dir.join("info");
    for dir in [&files_dir, &info_dir] {
        use std::os::unix::fs::DirBuilderExt;
        // Deleted files are nobody else's to read, wherever they were.
        fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(|e| e.to_string())?;
    }

    let base_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("trashed_item");
    let mut chosen_name = base_name.to_owned();
    let mut counter = 2u32;

    let (dest_file, dest_info, mut info_file) = loop {
        let candidate_file = files_dir.join(&chosen_name);
        let candidate_info = info_dir.join(format!("{chosen_name}.trashinfo"));
        if candidate_file.symlink_metadata().is_ok() {
            chosen_name = format!("{base_name}.{counter}");
            counter += 1;
            continue;
        }

        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }

        match opts.open(&candidate_info) {
            Ok(f) => break (candidate_file, candidate_info, f),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                chosen_name = format!("{base_name}.{counter}");
                counter += 1;
            }
            Err(e) => return Err(e.to_string()),
        }
    };

    let deletion_date = format_deletion_date(SystemTime::now());
    let info_contents = format_trashinfo(&abs, &deletion_date);
    if let Err(e) = info_file.write_all(info_contents.as_bytes()).and_then(|()| info_file.flush()) {
        drop(info_file);
        let _ = fs::remove_file(&dest_info);
        return Err(e.to_string());
    }
    drop(info_file);

    if let Err(e) = fs::rename(path, &dest_file) {
        if e.raw_os_error() == Some(libc::EXDEV) {
            if let Err(copy_err) = move_across_filesystems(path, &dest_file) {
                // A folder whose original won't go is whole in the Trash, and
                // maybe only there: its record stays, to restore it with.
                if dest_file.symlink_metadata().is_err() {
                    let _ = fs::remove_file(&dest_info);
                }
                return Err(copy_err.to_string());
            }
        } else {
            let _ = fs::remove_file(&dest_info);
            return Err(e.to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_program_that_really_opens_is_used() {
        assert!(open_first(&[("nl-no-such-program", &[]), ("false", &[]), ("true", &[])]));
        assert!(!open_first(&[("nl-no-such-program", &[]), ("false", &[])]));
        assert!(open_first(&[("sleep", &["2"]), ("false", &[])]), "still running: open");
    }

    #[test]
    fn gnome_files_gets_one_item_so_it_opens_one_window() {
        let uris = vec!["file:///a/1.jpg".to_owned(), "file:///a/2.jpg".to_owned()];
        assert_eq!(items_to_show(uris.clone(), "GNOME"), ["file:///a/1.jpg"]);
        assert_eq!(items_to_show(uris.clone(), "ubuntu:GNOME"), ["file:///a/1.jpg"]);
        assert_eq!(items_to_show(uris.clone(), "KDE"), uris);
        assert_eq!(items_to_show(uris.clone(), ""), uris);
    }

    #[test]
    fn screens_go_off_only_where_the_session_turns_them_back_on() {
        let session = |niri, wayland, x11, desktop| Session { niri, wayland, x11, desktop };
        let all = |_: &str| true;
        let none = |_: &str| false;
        let pick =
            |s: &Session<'_>, has: &dyn Fn(&str) -> bool, mutter: bool| pick_screen_off(s, has, || mutter);
        // niri, X11, Plasma and GNOME on Wayland each have a way.
        assert_eq!(pick(&session(true, true, true, "niri"), &all, false), Some(ScreenOff::Niri));
        assert_eq!(pick(&session(false, false, true, "xfce"), &all, false), Some(ScreenOff::Xset));
        assert_eq!(pick(&session(false, false, true, "kde"), &all, false), Some(ScreenOff::Xset));
        assert_eq!(pick(&session(false, true, true, "kde"), &all, false), Some(ScreenOff::KscreenDoctor));
        assert_eq!(pick(&session(false, true, true, "ubuntu:gnome"), &all, true), Some(ScreenOff::Mutter));
        // Without the program, or Mutter, there's none.
        assert_eq!(pick(&session(true, true, true, "niri"), &none, false), None);
        assert_eq!(pick(&session(false, false, true, "xfce"), &none, false), None);
        assert_eq!(pick(&session(false, true, true, "kde"), &none, false), None);
        assert_eq!(pick(&session(false, true, true, "gnome"), &all, false), None);
        // sway and Hyprland would leave the screens off until told otherwise.
        assert_eq!(pick(&session(false, true, true, "sway"), &all, true), None);
        assert_eq!(pick(&session(false, true, true, "hyprland"), &all, true), None);
        // No display at all (a service or SSH session).
        assert_eq!(pick(&session(false, false, false, ""), &all, true), None);
    }

    #[test]
    fn refuses_non_web_urls() {
        assert!(open_url("file:///etc/passwd").is_err());
        assert!(open_url("javascript:alert(1)").is_err());
        assert!(open_url("-http://example.com").is_err());
        assert!(open_url("http://").is_err());
    }

    #[test]
    fn validates_mailto_and_maps() {
        assert!(open_mailto("").is_err());
        assert!(open_mailto("not-an-email").is_err());
        assert!(open_mailto("-user@example.com").is_err());
        assert!(open_maps("   ").is_err());
    }

    #[test]
    fn formats_file_uri_with_percent_encoding() {
        assert_eq!(
            format_file_uri(Path::new("/home/user/My Documents/report #1 (final).pdf")),
            "file:///home/user/My%20Documents/report%20%231%20%28final%29.pdf"
        );
        assert_eq!(format_file_uri(Path::new("/tmp/100%_done?.txt")), "file:///tmp/100%25_done%3F.txt");
    }

    #[test]
    fn moves_file_to_freedesktop_trash() {
        let dir = tempfile::tempdir().unwrap();
        let trash = dir.path().join("Trash");
        let file = dir.path().join("my note #1.txt");
        fs::write(&file, b"hello").unwrap();

        recycle_file_in(&trash, &file).unwrap();
        assert!(!file.exists());
        assert!(trash.join("files").join("my note #1.txt").is_file());
        use std::os::unix::fs::PermissionsExt;
        for dir in ["files", "info"] {
            let mode = trash.join(dir).metadata().unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700, "{dir}");
        }
        let info_path = trash.join("info").join("my note #1.txt.trashinfo");
        assert!(info_path.is_file());

        let info_text = fs::read_to_string(&info_path).unwrap();
        assert!(info_text.starts_with("[Trash Info]\nPath="), "{info_text}");
        assert!(info_text.contains("my%20note%20%231.txt\n"), "{info_text}");
        assert!(!info_text.contains("DeletionDate=1970-01-01"), "{info_text}");
        assert!(info_text.contains("DeletionDate=20"), "{info_text}");

        let formatted =
            format_trashinfo(Path::new("/home/alice/My Files/test 100%.txt"), "2026-10-22T23:05:12");
        assert_eq!(
            formatted,
            "[Trash Info]\nPath=/home/alice/My%20Files/test%20100%25.txt\nDeletionDate=2026-10-22T23:05:12\n"
        );
    }

    #[test]
    fn parses_desktop_entry_exec_and_strips_field_codes() {
        let desktop = "\
[Desktop Entry]
Type=Application
Name=Firefox Web Browser
Exec=/usr/lib/firefox/firefox --new-window --url=%u --scale=100%% %F
Icon=firefox

[Desktop Action new-private-window]
Name=Open a New Private Window
Exec=/usr/lib/firefox/firefox --private-window %u
";
        let (prog, args) = parse_desktop_exec(desktop).expect("should parse Exec=");
        assert_eq!(prog, "/usr/lib/firefox/firefox");
        assert_eq!(args, vec!["--new-window", "--url=", "--scale=100%"]);
    }

    #[test]
    fn launch_app_executes_desktop_file() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("launched.txt");
        let desktop_path = dir.path().join("test-app.desktop");
        let desktop_contents = format!(
            "[Desktop Entry]\nType=Application\nName=TestApp\nExec=/bin/sh -c \"echo ok > '{}'\" %U\n",
            marker.display()
        );
        fs::write(&desktop_path, desktop_contents).unwrap();
        assert!(launch_app(&desktop_path).is_ok());
    }

    #[test]
    fn mailto_uri_validates_address() {
        assert_eq!(mailto_uri("  alice@example.com  ").as_deref(), Ok("mailto:alice@example.com"));
        assert_eq!(mailto_uri("MAILTO:alice+tag@example.com").as_deref(), Ok("mailto:alice+tag@example.com"));
        for bad in [
            "",
            "   ",
            "mailto:",
            "not-an-email",
            "-alice@example.com",
            "alice@example.com?subject=hi",
            "alice@example.com&cc=bob@example.com",
            "alice @example.com",
            "alice@example.com\r\nbcc:bob@example.com",
            "alice@example.com%0Abcc:bob@example.com",
            "alice@example.com%0d%0a",
        ] {
            assert!(mailto_uri(bad).is_err(), "{bad:?}");
        }
    }
}
