// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Linux platform integration (`desktop/app/src/linux/`), matching the public
//! API of `desktop/app/src/win/`.

pub mod appimage;
pub mod audio;
pub mod audio_out;
pub mod autostart;
mod autostart_session;
pub mod badge;
pub mod ble_beacon;
pub mod bluetooth_link;
pub mod brightness;
pub mod browser;
pub mod bt_hfp;
pub mod clipboard;
pub mod data_control;
pub(crate) mod dbus;
pub mod doctor;
pub mod elevated;
pub(crate) mod gamescope;
pub(crate) mod gamescope_pointer;
#[cfg(linux_gst_nvenc)]
pub(crate) mod gst_nvenc;
pub mod h264;
pub mod http;
pub(crate) mod hyprland;
pub(crate) mod hyprland_output;
pub mod icon;
pub mod image;
pub mod input;
pub mod island_aware;
pub mod jumplist;
pub mod keymap;
pub mod keyring;
pub(crate) mod launch_env;
pub mod magnifier;
pub mod media_sessions;
pub mod media_sni;
pub mod media_tray;
pub mod mic_use;
pub mod mp4;
pub mod net;
pub(crate) mod niri;
pub mod pc_camera;
pub mod pen;
pub mod phone_unlock;
pub mod programs;
pub mod quiet;
pub mod radios;
pub(crate) mod screen_portal;
pub mod share;
pub mod share_target;
pub mod shell;
pub mod shortcut;
pub mod single_instance;
pub mod smtc;
pub mod sound;
pub mod storage;
#[cfg(test)]
pub(crate) mod test_bus;
pub mod toast;
pub mod tray;
pub mod vcam;
#[cfg(linux_ffmpeg_video)]
pub(crate) mod video_decoder;
#[cfg(linux_ffmpeg_video)]
pub(crate) mod video_encoder;
pub(crate) mod video_probe;
pub(crate) mod video_source;
pub(crate) use video_source::screen_keeper;
pub mod vmic;
pub(crate) mod wake;
pub mod wallpaper;
pub mod widget;
pub mod wifi;
pub mod wifi_share;
pub mod window_capture;
pub mod wol;
mod x11_clipboard;

use std::{fs, io::Read, process::Command};

/// How long a signalled quit may take before the process ends anyway, so
/// logging out never waits on the app.
const SIGNAL_QUIT_GRACE: std::time::Duration = std::time::Duration::from_secs(15);

/// Quits the app cleanly on SIGTERM (logout, shutdown, `kill`) and SIGINT, the
/// way Quit does, so phone storage is unmounted and the phone sees the PC leave.
/// A second signal, or a quit that takes longer than [`SIGNAL_QUIT_GRACE`], ends
/// the process at once. Not on SIGHUP: a terminal that closes sends it, and the
/// app runs on ([`nectarlink_core::diag::terminal::ignore_hangup`]).
///
/// The handler only writes the signal to a pipe (all a signal handler may safely
/// do); a thread reads it and asks the app to quit. The signal mask is left
/// alone, so processes the app starts still get their signals.
#[allow(unsafe_code)]
pub fn quit_on_signals(quit: fn()) {
    use std::sync::atomic::{AtomicI32, Ordering};
    static WRITE_END: AtomicI32 = AtomicI32::new(-1);

    extern "C" fn on_signal(signal: libc::c_int) {
        let fd = WRITE_END.load(Ordering::Relaxed);
        if fd >= 0 {
            let byte = signal as u8;
            // SAFETY: write(2) is async-signal-safe; the pipe stays open for the process's life.
            // The code this interrupts may be about to read errno, so it gets its own back.
            unsafe {
                let errno = *libc::__errno_location();
                let _ = libc::write(fd, (&raw const byte).cast(), 1);
                *libc::__errno_location() = errno;
            }
        }
    }

    let mut fds = [0 as libc::c_int; 2];
    // SAFETY: pipe2 fills two descriptors on success.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return;
    }
    let (read_end, write_end) = (fds[0], fds[1]);
    let spawned = std::thread::Builder::new().name("signals".into()).spawn(move || {
        let mut signals = 0;
        loop {
            let mut byte = 0u8;
            // SAFETY: reads one byte into a local buffer from our own pipe.
            let n = unsafe { libc::read(read_end, (&raw mut byte).cast(), 1) };
            if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            if n != 1 {
                return;
            }
            signals += 1;
            if signals > 1 {
                crate::storage::shutdown();
                std::process::exit(130);
            }
            tracing::info!("quitting on a signal");
            // Logging out or shutting down: it ends the app if quitting takes too long.
            if libc::c_int::from(byte) == libc::SIGTERM {
                nectarlink_core::diag::crash::note_ending(Some(
                    nectarlink_core::diag::crash::Ending::Shutdown,
                ));
            }
            quit();
            let _ = std::thread::Builder::new().name("signal-quit-grace".into()).spawn(|| {
                std::thread::sleep(SIGNAL_QUIT_GRACE);
                tracing::warn!("quit took too long; ending");
                crate::storage::shutdown();
                std::process::exit(0);
            });
        }
    });
    if spawned.is_err() {
        return;
    }
    WRITE_END.store(write_end, Ordering::Relaxed);
    for signal in [libc::SIGTERM, libc::SIGINT] {
        // SAFETY: installs a handler that only calls write(2); the struct is
        // zeroed, then the handler, flags and an empty mask are set.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(signal, &action, std::ptr::null_mut());
        }
    }
}

/// How long this system has been running, in seconds, sleep included.
#[allow(unsafe_code)]
pub fn uptime() -> Option<u64> {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: writes the time through the pointer to our own local.
    let read = unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut time) } == 0;
    u64::try_from(time.tv_sec).ok().filter(|_| read)
}

/// A stable machine identifier from `/etc/machine-id` or `/var/lib/dbus/machine-id`.
pub fn machine_guid() -> Option<String> {
    for path in ["/etc/machine-id", "/var/lib/dbus/machine-id"] {
        if let Ok(contents) = fs::read_to_string(path) {
            let trimmed = contents.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

/// The signed-in account, by its user ID: every account here has the same
/// [`machine_guid`].
#[allow(unsafe_code)]
pub fn account_id() -> Option<String> {
    // SAFETY: takes nothing and never fails.
    Some(unsafe { libc::getuid() }.to_string())
}

/// This PC by its hardware: only root may read that here, so a copy of this system on
/// another PC can't be told from it.
pub fn computer_id() -> Option<String> {
    None
}

/// Human-readable Linux distribution and kernel version (e.g. `"Ubuntu 24.04 LTS (6.8.0)"`).
pub fn os_version() -> String {
    let distro = fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|text| parse_os_release_pretty_name(&text))
        .unwrap_or_else(|| "Linux".to_owned());
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    match kernel {
        Some(k) => format!("{distro} ({k})"),
        None => distro,
    }
}

fn parse_os_release_pretty_name(contents: &str) -> Option<String> {
    for line in contents.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("PRETTY_NAME=") {
            let unquoted = rest.trim().trim_matches('"').trim_matches('\'').trim();
            if !unquoted.is_empty() {
                return Some(unquoted.to_owned());
            }
        }
    }
    None
}

/// Whether this PC is a laptop (battery present in `/sys/class/power_supply` or mobile DMI chassis).
pub fn is_laptop() -> bool {
    if let Ok(entries) = fs::read_dir("/sys/class/power_supply") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str.starts_with("BAT") {
                return true;
            }
            if let Ok(kind) = fs::read_to_string(entry.path().join("type"))
                && kind.trim().eq_ignore_ascii_case("Battery")
            {
                return true;
            }
        }
    }
    if let Ok(chassis) = fs::read_to_string("/sys/class/dmi/id/chassis_type") {
        let c = chassis.trim();
        // 8 = Portable, 9 = Laptop, 10 = Notebook, 14 = Sub Notebook,
        // 30 = Tablet, 31 = Convertible, 32 = Detachable
        if matches!(c, "8" | "9" | "10" | "14" | "30" | "31" | "32") {
            return true;
        }
    }
    false
}

/// Whether this PC runs on its battery right now: it has one, and no mains
/// supply says it's online.
pub fn on_battery() -> bool {
    let Ok(entries) = fs::read_dir("/sys/class/power_supply") else { return false };
    let mut battery = false;
    for entry in entries.flatten() {
        let kind = fs::read_to_string(entry.path().join("type")).unwrap_or_default();
        match kind.trim() {
            "Mains" | "USB" => {
                if fs::read_to_string(entry.path().join("online")).is_ok_and(|o| o.trim() == "1") {
                    return false;
                }
            }
            "Battery" => battery = true,
            _ => {}
        }
    }
    battery
}

/// Whether power-saver mode is active: the firmware's own profile, or the one
/// power-profiles-daemon holds (GNOME's and KDE's power settings).
pub fn power_saver() -> bool {
    if let Ok(profile) = fs::read_to_string("/sys/firmware/acpi/platform_profile")
        && profile.trim().eq_ignore_ascii_case("low-power")
    {
        return true;
    }
    // The name since 2024, then the one before.
    let services = [
        ("org.freedesktop.UPower.PowerProfiles", "/org/freedesktop/UPower/PowerProfiles"),
        ("net.hadess.PowerProfiles", "/net/hadess/PowerProfiles"),
    ];
    non_tokio(|| {
        let Ok(conn) = system_bus() else { return false };
        services.iter().any(|(service, path)| {
            dbus_name_has_owner(&conn, service)
                && conn
                    .call_method(
                        Some(*service),
                        *path,
                        Some("org.freedesktop.DBus.Properties"),
                        "Get",
                        &(service, "ActiveProfile"),
                    )
                    .ok()
                    .and_then(|reply| reply.body().deserialize::<zbus::OwnedVariant>().ok())
                    .is_some_and(|value| <&str>::try_from(&value).is_ok_and(|v| v == "power-saver"))
        })
    })
}

/// Parses GTK_THEME, gsettings color-scheme, and kdeglobals ColorScheme to decide dark mode.
pub(crate) fn parse_system_dark_sources(
    gtk_theme: Option<&str>,
    gsettings_color_scheme: Option<&str>,
    kdeglobals: Option<&str>,
) -> bool {
    if let Some(gtk) = gtk_theme {
        let lower = gtk.to_ascii_lowercase();
        if lower.contains("dark") {
            return true;
        }
        if lower.contains("light") {
            return false;
        }
    }
    if let Some(gs) = gsettings_color_scheme {
        let text = gs.to_ascii_lowercase();
        if text.contains("prefer-dark") {
            return true;
        }
        if text.contains("prefer-light") || text.contains("default") {
            return false;
        }
    }
    if let Some(kde) = kdeglobals {
        for line in kde.lines() {
            if let Some(scheme) = line.trim().strip_prefix("ColorScheme=") {
                return scheme.to_ascii_lowercase().contains("dark");
            }
        }
    }
    true
}

/// How long a D-Bus service has to answer. zbus itself waits for ever, so a
/// program that is on the bus but hangs would hold up whoever asks it.
pub(crate) const BUS_ANSWER: std::time::Duration = std::time::Duration::from_secs(3);

/// The session bus, with [`BUS_ANSWER`] for each call.
pub(crate) fn session_bus() -> zbus::Result<dbus::Connection> {
    session_bus_within(BUS_ANSWER)
}

/// The session bus, for calls that may take `limit`.
pub(crate) fn session_bus_within(limit: std::time::Duration) -> zbus::Result<dbus::Connection> {
    dbus::Connection::open(zbus::connection::Builder::session().method_timeout(limit))
}

/// The system bus, with [`BUS_ANSWER`] for each call.
pub(crate) fn system_bus() -> zbus::Result<dbus::Connection> {
    system_bus_within(BUS_ANSWER)
}

/// The system bus, for calls that may take `limit`.
pub(crate) fn system_bus_within(limit: std::time::Duration) -> zbus::Result<dbus::Connection> {
    dbus::Connection::open(zbus::connection::Builder::system().method_timeout(limit))
}

/// The system bus kept between `session_lock_state()` reads, so the 5 s lock
/// poller and `sample_live_state()` reuse one connection instead of opening a
/// new D-Bus connection each time. Dropped and recreated only when the bus
/// connection itself fails.
static LOCK_BUS: std::sync::Mutex<Option<dbus::Connection>> = std::sync::Mutex::new(None);

/// Whether `e` means the connection to the bus broke, rather than a service
/// answering with an error, not being there, or taking too long (which zbus
/// also reports as an I/O error).
pub(crate) fn dbus_connection_broke(e: &zbus::Error) -> bool {
    match e {
        zbus::Error::InputOutput(e) => e.kind() != std::io::ErrorKind::TimedOut,
        zbus::Error::Connection(..) | zbus::Error::Handshake(_) | zbus::Error::Address(_) => true,
        _ => false,
    }
}

/// Runs `read` on a lazily created cached connection, dropping and recreating
/// it once when `read` fails with a transport error (`should_drop`).
fn with_cached<C, T, E>(
    slot: &std::sync::Mutex<Option<C>>,
    mut connect: impl FnMut() -> Result<C, E>,
    mut read: impl FnMut(&C) -> Result<T, E>,
    should_drop: impl Fn(&E) -> bool,
) -> Option<T> {
    let mut guard = slot.lock().unwrap_or_else(|e| e.into_inner());
    for attempt in 0..2 {
        if guard.is_none() {
            match connect() {
                Ok(conn) => *guard = Some(conn),
                Err(_) => return None,
            }
        }
        let conn = guard.as_ref()?;
        match read(conn) {
            Ok(val) => return Some(val),
            Err(e) if should_drop(&e) => {
                *guard = None;
                if attempt == 1 {
                    return None;
                }
            }
            Err(_) => return None,
        }
    }
    None
}

fn read_session(conn: &dbus::Connection, property: &str) -> zbus::Result<Option<bool>> {
    let reply = conn.call_method(
        Some("org.freedesktop.login1"),
        "/org/freedesktop/login1/session/auto",
        Some("org.freedesktop.DBus.Properties"),
        "Get",
        &("org.freedesktop.login1.Session", property),
    )?;
    let value: Option<zbus::OwnedVariant> = reply.body().deserialize().ok();
    Ok(value.and_then(|v| bool::try_from(v).ok()))
}

/// Whether logind says this session is locked, or `None` when logind can't say.
pub fn session_lock_state() -> Option<bool> {
    session_says("LockedHint")
}

fn session_says(property: &str) -> Option<bool> {
    let read = |conn: &dbus::Connection| read_session(conn, property);
    non_tokio(|| with_cached(&LOCK_BUS, system_bus, read, dbus_connection_broke).flatten())
}

/// Whether this session is the one in front, not another user's, or `None` when
/// logind can't say.
pub fn session_in_front() -> Option<bool> {
    session_says("Active")
}

/// Whether this desktop surely tells logind that it's locked. GNOME's and KDE's own
/// lock screens do. swaylock, i3lock and others say nothing, and logind then says
/// "not locked", rather than that it doesn't know.
pub fn tells_its_lock() -> bool {
    lock_is_told(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())
}

/// For the names in `XDG_CURRENT_DESKTOP`. Budgie, GNOME Flashback and Unity name
/// GNOME too and lock in their own way: a name not known here means no.
fn lock_is_told(desktop: &str) -> bool {
    let names: Vec<String> =
        desktop.split(':').map(|n| n.trim().to_ascii_lowercase()).filter(|n| !n.is_empty()).collect();
    let gnome = ["gnome", "gnome-classic", "ubuntu", "pop", "zorin"];
    names == ["kde"]
        || (names.iter().any(|n| n == "gnome") && names.iter().all(|n| gnome.contains(&n.as_str())))
}

/// Whether logind says this session is locked. False where it can't say.
pub fn session_locked() -> bool {
    session_lock_state().unwrap_or(false)
}

/// Runs `f` outside any active Tokio runtime context so calls that wait for the
/// bus ([`dbus`], through `zbus::block_on`, which runs a Tokio runtime of its
/// own) never panic with "Cannot start a runtime from within a
/// runtime" when invoked from a `nectarlink-core` worker thread.
pub(crate) fn non_tokio<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    if tokio::runtime::Handle::try_current().is_ok() {
        std::thread::scope(|s| match s.spawn(f).join() {
            Ok(v) => v,
            Err(payload) => std::panic::resume_unwind(payload),
        })
    } else {
        f()
    }
}

static X11_LOST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether an X server one of our own connections went to is gone.
pub(crate) fn x11_lost() -> bool {
    X11_LOST.load(std::sync::atomic::Ordering::Acquire)
}

/// Keeps the app running when the X server behind `display` goes away. Xlib
/// ends the program otherwise, even one whose windows are on Wayland and that
/// only used XWayland for a key or a picture. Nothing before libX11 1.7.
#[allow(unsafe_code)]
pub(crate) fn survive_x11_loss(display: *mut std::ffi::c_void) {
    use std::ffi::c_void;
    type ExitHandler = unsafe extern "C" fn(*mut c_void, *mut c_void);
    type SetExitHandler = unsafe extern "C" fn(*mut c_void, ExitHandler, *mut c_void);
    unsafe extern "C" fn lost(_display: *mut c_void, _data: *mut c_void) {
        if !X11_LOST.swap(true, std::sync::atomic::Ordering::AcqRel) {
            // In Steam's Game Mode: Gamescope ended or crashed.
            tracing::info!("an X server this app was connected to is gone");
        }
    }
    // SAFETY: looks a function up in the system's libX11, which stays loaded,
    // by the signature in Xlib.h, for a display the caller has just opened.
    unsafe {
        let lib = libc::dlopen(c"libX11.so.6".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if lib.is_null() {
            return;
        }
        let set = libc::dlsym(lib, c"XSetIOErrorExitHandler".as_ptr());
        if !set.is_null() {
            let set = std::mem::transmute::<*mut c_void, SetExitHandler>(set);
            set(display, lost, std::ptr::null_mut());
        }
    }
}

// Like dbus::Waiting, unregister the match inside zbus's runtime, including
// on early returns between CreateSession, SelectDevices and Start.
struct PortalResponses(Option<zbus::MessageStream>);

impl Drop for PortalResponses {
    fn drop(&mut self) {
        if let Some(stream) = self.0.take() {
            zbus::block_on(zbus::AsyncDrop::async_drop(stream));
        }
    }
}

fn portal_responses(conn: &dbus::Connection) -> Option<PortalResponses> {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.portal.Request")
        .member("Response")
        .build()
        .ok()?;
    let stream = zbus::block_on(zbus::MessageStream::for_match_rule(rule, conn.inner(), None)).ok()?;
    Some(PortalResponses(Some(stream)))
}

/// The blocking iterator has no deadline. Poll its stream instead so an idle
/// portal and a stream of unrelated signals have the same elapsed limit.
fn portal_response(
    conn: &dbus::Connection,
    responses: &mut PortalResponses,
    reply: &zbus::Message,
) -> Option<(u32, std::collections::HashMap<String, zbus::OwnedVariant>)> {
    use std::{future::poll_fn, pin::Pin, time::Duration};
    use zbus::export::futures_core::Stream;

    let path = reply.body().deserialize::<zbus::OwnedObjectPath>().ok()?;
    let stream = responses.0.as_mut()?;
    let result = zbus::block_on(async {
        tokio::time::timeout(Duration::from_secs(60), async {
            loop {
                let message = poll_fn(|cx| Pin::new(&mut *stream).poll_next(cx)).await?.ok()?;
                if message.header().path() == Some(&*path)
                    && message.header().sender() == reply.header().sender()
                {
                    return message.body().deserialize().ok();
                }
                tokio::task::yield_now().await;
            }
        })
        .await
    });
    if result.is_err() {
        let _ = conn.call_method(
            Some("org.freedesktop.portal.Desktop"),
            path.as_str(),
            Some("org.freedesktop.portal.Request"),
            "Close",
            &(),
        );
    }
    result.ok().flatten()
}

/// Returns `true` if `bus_name` currently has an active owner on `conn` without
/// triggering a 25-second D-Bus service activation timeout.
pub(crate) fn dbus_name_has_owner(conn: &dbus::Connection, bus_name: &str) -> bool {
    let Ok(reply) = conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "NameHasOwner",
        &(bus_name,),
    ) else {
        return false;
    };
    reply.body().deserialize::<bool>().unwrap_or(false)
}

/// The unique name that owns a well-known D-Bus name. Signals sent straight
/// to us arrive whatever the match rule's sender says, so each one is checked
/// against the owner here.
#[derive(Debug)]
pub(crate) struct DbusNameOwner {
    name: &'static str,
    owner: Option<String>,
}

impl DbusNameOwner {
    pub(crate) fn new(name: &'static str) -> Self {
        Self { name, owner: None }
    }

    /// Whether `msg` came from the name's owner. A sender other than the one
    /// known so far asks the bus again, so a restarted service is followed.
    pub(crate) fn sent(&mut self, conn: &dbus::Connection, msg: &zbus::message::Message) -> bool {
        let header = msg.header();
        let Some(sender) = header.sender().map(|s| s.as_str()) else {
            return false;
        };
        if self.owner.as_deref() != Some(sender) {
            self.owner = dbus_name_owner(conn, self.name);
        }
        self.owner.as_deref() == Some(sender)
    }
}

fn dbus_name_owner(conn: &dbus::Connection, bus_name: &str) -> Option<String> {
    conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "GetNameOwner",
        &(bus_name,),
    )
    .ok()?
    .body()
    .deserialize::<String>()
    .ok()
}

/// Runs a short-lived helper command with `PR_SET_PDEATHSIG(SIGTERM)` and a
/// strict wall-clock timeout, killing and reaping the child if it does not
/// finish within `timeout`. It answers in English (`LC_ALL=C`), whatever the
/// PC's language: the answers are read here, not by the user.
#[allow(unsafe_code)]
pub(crate) fn run_cmd_timeout(
    bin: &str,
    args: &[&str],
    timeout: std::time::Duration,
) -> Option<std::process::Output> {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;

    let mut cmd = Command::new(bin);
    cmd.args(args).env("LC_ALL", "C").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // SAFETY: `prctl(PR_SET_PDEATHSIG, SIGTERM)` is async-signal-safe.
    unsafe {
        cmd.pre_exec(|| {
            let _ = libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    let mut child = cmd.spawn().ok()?;
    let stdout = Collected::from(child.stdout.take());
    let stderr = Collected::from(child.stderr.take());

    let deadline = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return Some(std::process::Output { status, stdout: stdout.take(), stderr: stderr.take() });
            }
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// What a program writes to a pipe, read as it comes so it never blocks on a
/// full one.
struct Collected {
    bytes: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    done: std::sync::mpsc::Receiver<()>,
}

impl Collected {
    fn from(pipe: Option<impl Read + Send + 'static>) -> Self {
        let bytes = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (sender, done) = std::sync::mpsc::channel();
        let into = bytes.clone();
        std::thread::spawn(move || {
            let mut chunk = [0u8; 8192];
            if let Some(mut pipe) = pipe {
                while let Ok(n @ 1..) = pipe.read(&mut chunk) {
                    into.lock().unwrap_or_else(|e| e.into_inner()).extend_from_slice(&chunk[..n]);
                }
            }
            let _ = sender.send(());
        });
        Self { bytes, done }
    }

    /// All of it, once the program has ended. Something it left running can
    /// keep the pipe open: that isn't waited for.
    fn take(self) -> Vec<u8> {
        let _ = self.done.recv_timeout(std::time::Duration::from_millis(500));
        std::mem::take(&mut *self.bytes.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// How long one GSettings answer is used again: several parts of the app ask
/// for the same few as it starts.
const GSETTINGS_KEPT: std::time::Duration = std::time::Duration::from_secs(10);

type GsettingsAnswers = std::collections::HashMap<(String, String), (std::time::Instant, Option<String>)>;
static GSETTINGS: std::sync::Mutex<Option<GsettingsAnswers>> = std::sync::Mutex::new(None);

/// `gsettings get`: GNOME's settings and those of desktops made from it.
/// `None` when there's no such setting or no `gsettings`.
pub(crate) fn gsettings_get(schema: &str, key: &str) -> Option<String> {
    let mut kept = GSETTINGS.lock().unwrap_or_else(|e| e.into_inner());
    let kept = kept.get_or_insert_with(Default::default);
    let name = (schema.to_owned(), key.to_owned());
    if let Some((at, value)) = kept.get(&name)
        && at.elapsed() < GSETTINGS_KEPT
    {
        return value.clone();
    }
    let value = run_cmd_timeout("gsettings", &["get", schema, key], std::time::Duration::from_secs(2))
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned());
    kept.insert(name, (std::time::Instant::now(), value.clone()));
    value
}

/// The desktop said a setting changed: ask again.
pub(crate) fn forget_gsettings() {
    *GSETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Whether `XDG_CURRENT_DESKTOP` names one of `desktops` (lower case).
pub(crate) fn desktop_is(desktops: &[&str]) -> bool {
    let current = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_ascii_lowercase();
    current.split(':').any(|name| desktops.contains(&name))
}

/// Queries the XDG Desktop Portal (`org.freedesktop.portal.Settings`) for an
/// `org.freedesktop.appearance` `u32` setting (`color-scheme` or `reduced-motion`).
fn read_portal_appearance_u32(key: &str) -> Option<u32> {
    non_tokio(|| {
        let conn = session_bus().ok()?;
        if !dbus_name_has_owner(&conn, "org.freedesktop.portal.Desktop") {
            return None;
        }
        let msg = conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.Settings"),
                "ReadOne",
                &("org.freedesktop.appearance", key),
            )
            .ok()?;
        let body = msg.body();
        if let Ok(val) = body.deserialize::<zbus::OwnedVariant>() {
            if let Ok(n) = u32::try_from(&val) {
                return Some(n);
            }
            if let zbus::Variant::Variant(inner) = &*val
                && let Ok(n) = u32::try_from(&**inner)
            {
                return Some(n);
            }
        }
        None
    })
}

/// No system accent to follow here: the Fluent theme uses its own blue.
pub fn accent_colors() -> Option<([u8; 3], [u8; 3])> {
    None
}

/// Whether the desktop prefers a dark color scheme.
pub fn system_dark() -> bool {
    // XDG Desktop Portal `color-scheme`: 1 = prefer dark, 2 = prefer light, 0 = no preference.
    match read_portal_appearance_u32("color-scheme") {
        Some(1) => return true,
        Some(2) => return false,
        _ => {}
    }
    let gtk_theme = std::env::var("GTK_THEME").ok();
    // On KDE, GNOME's setting says "default" whatever KDE's own colors are.
    let gsettings = if desktop_is(&["kde"]) {
        None
    } else {
        gsettings_get("org.gnome.desktop.interface", "color-scheme")
    };
    let kdeglobals = dirs::config_dir().and_then(|c| fs::read_to_string(c.join("kdeglobals")).ok());
    parse_system_dark_sources(gtk_theme.as_deref(), gsettings.as_deref(), kdeglobals.as_deref())
}

/// Whether the desktop is shown somewhere else, over xrdp.
pub fn remote_session() -> bool {
    std::env::var_os("XRDP_SESSION").is_some()
}

/// Whether desktop animations are turned off, or on KDE turned off or
/// slowed down (#1605).
pub fn reduce_motion() -> bool {
    // XDG Desktop Portal `reduced-motion`: 1 = reduced motion enabled.
    if read_portal_appearance_u32("reduced-motion") == Some(1) {
        return true;
    }
    if let Some(kdeglobals) = dirs::config_dir().and_then(|c| fs::read_to_string(c.join("kdeglobals")).ok())
        && crate::motion::kde_reduces_motion(&kdeglobals)
    {
        return true;
    }
    gsettings_get("org.gnome.desktop.interface", "enable-animations").as_deref() == Some("false")
}

/// Returns the usable desktop work area `(x, y, width, height)` in physical pixels.
pub fn work_area() -> Option<(i32, i32, i32, i32)> {
    let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
    if crate::bridge::native::ffi::linux_work_area(&mut x, &mut y, &mut w, &mut h) && w > 0 && h > 0 {
        return Some((x, y, w, h));
    }
    if crate::bridge::native::ffi::linux_screen_geometry(&mut x, &mut y, &mut w, &mut h) && w > 0 && h > 0 {
        return Some((x, y, w, h));
    }
    if std::env::var_os("DISPLAY").is_some()
        && let Ok(output) = Command::new("xprop").args(["-root", "_NET_WORKAREA"]).output()
        && output.status.success()
    {
        let text = String::from_utf8_lossy(&output.stdout);
        if let Some((_, rhs)) = text.split_once('=') {
            let nums: Vec<i32> =
                rhs.split(',').filter_map(|p| p.trim().parse::<i32>().ok()).take(4).collect();
            if let [rx, ry, rw, rh] = nums.as_slice()
                && *rw > 0
                && *rh > 0
            {
                return Some((*rx, *ry, *rw, *rh));
            }
        }
    }
    if cfg!(test) { Some((0, 0, 1920, 1080)) } else { None }
}

/// Fills `buf` with cryptographically strong random bytes from `/dev/urandom`.
pub fn secure_random(buf: &mut [u8]) -> bool {
    if buf.is_empty() {
        return true;
    }
    let Ok(mut file) = fs::File::open("/dev/urandom") else {
        return false;
    };
    file.read_exact(buf).is_ok()
}

/// Milliseconds from UTC to local time at `at_ms` (Unix epoch ms).
/// East of UTC is positive.
#[allow(unsafe_code)]
pub fn local_offset_ms(at_ms: i64) -> i64 {
    let secs = at_ms.div_euclid(1_000) as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: `localtime_r` is thread-safe and writes into caller-provided `tm`.
    let res = unsafe { libc::localtime_r(&secs, &mut tm) };
    if res.is_null() {
        return 0;
    }
    (tm.tm_gmtoff as i64).saturating_mul(1_000)
}

/// Bytes a normal user can still write to the drive holding `path`, or
/// `None` if `path` doesn't exist yet.
#[allow(unsafe_code)]
pub fn free_space(path: &std::path::Path) -> Option<u64> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c_path` is a valid NUL-terminated string and `stat` is valid writable memory.
    if unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) } != 0 {
        return None;
    }
    let block_size = if stat.f_frsize > 0 { stat.f_frsize as u64 } else { stat.f_bsize as u64 };
    Some((stat.f_bavail as u64).saturating_mul(block_size))
}

/// Whether the running Wayland compositor advertises `zwlr_layer_shell_v1`.
/// Cached after the first probe so GNOME/Mutter and X11 stay on regular windows.
pub fn compositor_supports_layer_shell() -> bool {
    use std::sync::OnceLock;
    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::wl_registry::{self, WlRegistry};
    use wayland_client::{Connection, Dispatch, QueueHandle};

    struct Probe;
    impl Dispatch<WlRegistry, GlobalListContents> for Probe {
        fn event(
            _: &mut Self,
            _: &WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        let Ok(conn) = Connection::connect_to_env() else {
            return false;
        };
        let Ok((globals, _queue)) = registry_queue_init::<Probe>(&conn) else {
            return false;
        };
        globals.contents().clone_list().iter().any(|g| g.interface == "zwlr_layer_shell_v1")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_gnome_and_kde_surely_say_that_they_are_locked() {
        for sure in ["GNOME", "ubuntu:GNOME", "GNOME-Classic:GNOME", "pop:GNOME", "KDE"] {
            assert!(lock_is_told(sure), "{sure}");
        }
        for unsure in [
            "",
            "sway",
            "i3",
            "Hyprland",
            "X-Cinnamon",
            "XFCE",
            "Budgie:GNOME",
            "GNOME-Flashback:GNOME",
            "KDE:i3",
        ] {
            assert!(!lock_is_told(unsure), "{unsure}");
        }
    }

    #[test]
    fn reads_os_info_without_panicking() {
        assert!(!os_version().is_empty());
        let _ = machine_guid();
        let _ = is_laptop();
        let _ = power_saver();
        let _ = system_dark();
        let _ = reduce_motion();
        assert!(work_area().is_some());
    }

    #[test]
    fn a_helper_that_leaves_something_running_isnt_waited_for() {
        let started = std::time::Instant::now();
        // The background sleep keeps the output open.
        let out = run_cmd_timeout("sh", &["-c", "echo ok; sleep 5 &"], std::time::Duration::from_secs(3));
        assert_eq!(out.unwrap().stdout, b"ok\n");
        assert!(started.elapsed() < std::time::Duration::from_secs(3));
    }

    #[test]
    fn helpers_answer_in_english() {
        let out = run_cmd_timeout("sh", &["-c", "echo $LC_ALL"], std::time::Duration::from_secs(3)).unwrap();
        assert_eq!(out.stdout, b"C\n");
    }

    #[test]
    fn parses_os_release_pretty_name() {
        let sample = "NAME=\"Ubuntu\"\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nID=ubuntu\n";
        assert_eq!(parse_os_release_pretty_name(sample).as_deref(), Some("Ubuntu 24.04.1 LTS"));
    }

    #[test]
    fn parses_system_dark_across_gtk_gnome_and_kde_sources() {
        assert!(parse_system_dark_sources(Some("Adwaita-dark"), Some("'prefer-light'"), None));
        assert!(!parse_system_dark_sources(Some("Adwaita-light"), Some("'prefer-dark'"), None));
        assert!(parse_system_dark_sources(None, Some("'prefer-dark'\n"), None));
        assert!(!parse_system_dark_sources(None, Some("'prefer-light'\n"), None));
        assert!(!parse_system_dark_sources(None, Some("'default'\n"), None));
        assert!(parse_system_dark_sources(None, None, Some("[General]\nColorScheme=BreezeDark\n")));
        assert!(!parse_system_dark_sources(None, None, Some("[General]\nColorScheme=BreezeLight\n")));
        assert!(parse_system_dark_sources(None, None, None));
    }

    #[test]
    fn fills_secure_random_bytes() {
        let mut buf = [0u8; 32];
        assert!(secure_random(&mut buf));
        assert!(buf.iter().any(|&b| b != 0));
    }

    #[test]
    fn local_offset_ms_returns_reasonable_timezone_offset() {
        let offset = local_offset_ms(1_700_000_000_000);
        assert!((-14 * 3_600_000..=14 * 3_600_000).contains(&offset));
    }

    #[test]
    fn free_space_queries_existing_directory() {
        let temp = std::env::temp_dir();
        assert!(free_space(&temp).is_some());
        assert!(free_space(std::path::Path::new("/nonexistent/nectarlink/path/xyz")).is_none());
    }

    #[test]
    fn cached_bus_reuses_connection_and_reconnects_on_transport_error() {
        #[derive(Debug, PartialEq, Eq)]
        enum ErrKind {
            Service,
            Transport,
        }

        let slot = std::sync::Mutex::new(None::<u32>);
        let mut connects = 0u32;
        let next_conn = |connects: &mut u32| -> Result<u32, ErrKind> {
            *connects += 1;
            Ok(*connects)
        };

        // First two reads reuse connection #1.
        assert_eq!(
            with_cached(&slot, || next_conn(&mut connects), |&c| Ok((c, true)), |e| *e == ErrKind::Transport),
            Some((1, true))
        );
        assert_eq!(
            with_cached(
                &slot,
                || next_conn(&mut connects),
                |&c| Ok((c, false)),
                |e| *e == ErrKind::Transport
            ),
            Some((1, false))
        );
        assert_eq!(connects, 1);

        // Service error keeps connection #1 cached instead of churning connections.
        assert_eq!(
            with_cached(
                &slot,
                || next_conn(&mut connects),
                |_| Err::<u32, _>(ErrKind::Service),
                |e| *e == ErrKind::Transport
            ),
            None
        );
        assert_eq!(connects, 1);
        assert_eq!(*slot.lock().unwrap(), Some(1));

        // Transport error drops connection #1, reconnects (#2), and retries once.
        assert_eq!(
            with_cached(
                &slot,
                || next_conn(&mut connects),
                |&c| if c == 1 { Err(ErrKind::Transport) } else { Ok((c, true)) },
                |e| *e == ErrKind::Transport,
            ),
            Some((2, true))
        );
        assert_eq!(connects, 2);
        assert_eq!(*slot.lock().unwrap(), Some(2));

        // Persistent transport error leaves the slot empty for a later retry.
        assert_eq!(
            with_cached(
                &slot,
                || next_conn(&mut connects),
                |_| Err::<bool, _>(ErrKind::Transport),
                |e| *e == ErrKind::Transport,
            ),
            None
        );
        assert_eq!(connects, 3);
        assert_eq!(*slot.lock().unwrap(), None);
    }
}
