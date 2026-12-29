// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The core stopped for good while the app runs (#1698): Windows had no
//! resources left, and tokio's I/O driver panicked
//! ([`nectarlink_core::diag::crash::on_io_driver_panic`]). Nothing on the core's
//! runtime can be relied on after that, timeouts included, so everything here
//! runs on one plain thread, started with the app: at the time it's needed,
//! Windows may not start another.
//!
//! The first time, NectarLink opens itself again: a new copy starts, waits
//! until this one has saved and ended, and opens where this one was, in the tray
//! or with its window. When it stopped less than [`REOPEN_AGAIN_AFTER`] ago, or
//! the new copy doesn't start, this one stays open and says so, with a button
//! that opens it again. The new copy says the same when its core can't start
//! either; it says that it reopened only once the core is ready.
//!
//! A copy opened by the user or with the system, whose core can't start, stays open
//! and says so too ([`not_started`]). Out of sight it first tries for a moment, as
//! right after a sign-in that's often over by then.
//!
//! It opens again the same way, with the core fine, when the graphics driver gives
//! it nothing to draw with (`cpp/drawing.cpp`, #1838): how Qt draws is settled for
//! as long as the app runs. The new copy draws with the processor, so it can't come
//! to this again, and the start after that has the graphics card again.

use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicI32, Ordering},
    },
    thread::Thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use nectarlink_core::diag::crash;
use serde::{Deserialize, Serialize};

use crate::{
    core_host,
    i18n::tr,
    platform::toast,
    quit_watchdog::DEADLINE,
    state::{Changes, CoreStatus},
};

/// The flag the new copy starts with, followed by why ([`Why`]).
pub const REOPENED_ARG: &str = "--reopened";
/// The toast "device" of what's said here.
pub const TOAST_GROUP: &str = "core-stop";
const TOAST_KEY: &str = "stopped";
/// The toast's button that opens NectarLink again.
pub const ACTION_REOPEN: &str = "reopen";

/// Stopped again sooner than this, it only says so: a PC that keeps running out
/// would have NectarLink closing and opening all day.
const REOPEN_AGAIN_AFTER: Duration = Duration::from_secs(30 * 60);
/// When it last stopped, in the diagnostics folder.
const NOTE_FILE: &str = "core-stop.json";
/// Written by the new copy once it knows it can run, and waits, in the diagnostics folder.
const READY_FILE: &str = "reopen-ready";
/// How long the new copy may take to get that far.
const READY_WITHIN: Duration = Duration::from_secs(15);
const LOOK_EVERY: Duration = Duration::from_millis(100);
/// How long recordings may take to be finished.
pub const RECORDINGS_WITHIN: Duration = Duration::from_secs(6);
/// How long the interface may take to start quitting, before what it would save
/// is saved from here.
const UI_WITHIN: Duration = Duration::from_secs(4);
/// How long an update that's under way may hold up opening again without the
/// graphics card.
const UPDATE_WITHIN: Duration = Duration::from_secs(10);
/// How long quitting may take once the core has stopped, recordings included.
const QUIT_WITHIN: Duration = Duration::from_secs(15);
/// The same while the core runs: recordings get the time they always have at quit, and
/// what follows them ends by itself in the watchdog's.
const QUIT_WITH_CORE_WITHIN: Duration =
    UI_WITHIN.saturating_add(crate::mirror::SAVE_WAIT).saturating_add(DEADLINE).saturating_add(UI_WITHIN);
/// How long the new copy waits for this one to end: longer than all of the above.
pub const OLD_COPY_TAKES: Duration = Duration::from_secs(75);
/// How often more, and how far apart, a new copy tries to start its core: Windows
/// may need a moment to have something to give again. Not for long, as nothing is
/// on screen until then: after that it opens to say that NectarLink stopped.
const START_TRIES: u32 = 5;
const START_EVERY: Duration = Duration::from_secs(3);

static STOPPED: AtomicBool = AtomicBool::new(false);
/// Why the core never started, in a copy that wasn't opened by the one before.
static NOT_STARTED: OnceLock<String> = OnceLock::new();
/// A window couldn't be drawn with the graphics card.
static CANT_DRAW: AtomicBool = AtomicBool::new(false);
/// The system's error code, 0 when the panic had none.
static CODE: AtomicI32 = AtomicI32::new(0);
/// The user pressed Reopen.
static ASKED: AtomicBool = AtomicBool::new(false);
/// The app is quitting, with the core stopped.
static QUITTING: AtomicBool = AtomicBool::new(false);
/// The thread that acts on the above.
static WATCHER: OnceLock<Thread> = OnceLock::new();
/// The window or the tray icon is up, in a copy opened by the one before it.
static INTERFACE_UP: AtomicBool = AtomicBool::new(false);
/// Whether the main window is on screen, not minimized or closed to the tray.
static WINDOW_SHOWN: AtomicBool = AtomicBool::new(false);

/// What the new copy needs from how this one was started.
#[derive(Debug, Clone, Default)]
pub struct Started {
    pub data_dir: Option<PathBuf>,
    pub minimized: bool,
    #[cfg(debug_assertions)]
    pub qml_from: Option<PathBuf>,
}

/// Why this copy was opened by the one before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// By itself: the system had no resources left.
    Resources,
    /// By itself: the core stopped with another error.
    Other,
    /// The user pressed Reopen.
    Asked,
    /// By itself: the graphics driver gave nothing to draw with. This copy draws
    /// with the processor.
    CantDraw,
}

impl Why {
    fn as_str(self) -> &'static str {
        match self {
            Why::Resources => "resources",
            Why::Other => "other",
            Why::Asked => "asked",
            Why::CantDraw => "cant-draw",
        }
    }

    /// What has to work before the copy that opened this one is told to end, with
    /// `check` for what the core runs on. Not when the user asked for it: that copy
    /// may be what holds it, and then Reopen could never work. This one says so
    /// itself if its core doesn't start.
    pub fn before_ready(self, check: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        if self == Why::Asked { Ok(()) } else { check() }
    }

    /// How long recordings may take to be finished in the copy that ends. Without a core
    /// there's nothing more to come; with it, a long one's sound still has to go in.
    fn recordings_within(self) -> Duration {
        if self == Why::CantDraw { crate::mirror::SAVE_WAIT } else { RECORDINGS_WITHIN }
    }

    /// How long that copy may take to end, recordings included.
    fn quit_within(self) -> Duration {
        if self == Why::CantDraw { QUIT_WITH_CORE_WITHIN } else { QUIT_WITHIN }
    }

    /// From the command line. Anything unknown reads as asked: nothing is said.
    pub fn parse(text: &str) -> Why {
        match text {
            "resources" => Why::Resources,
            "other" => Why::Other,
            "cant-draw" => Why::CantDraw,
            _ => Why::Asked,
        }
    }
}

/// Whether the core has stopped, or never started in a reopened copy: nothing may
/// wait for its runtime any more.
pub fn stopped() -> bool {
    STOPPED.load(Ordering::Acquire)
}

/// Whether `code` says the system ran out of what programs share: its non-paged
/// pool, socket buffers, memory or quotas.
fn out_of_resources(code: i32) -> bool {
    const ERROR_NOT_ENOUGH_MEMORY: i32 = 8;
    const ERROR_OUTOFMEMORY: i32 = 14;
    const ERROR_NO_SYSTEM_RESOURCES: i32 = 1450;
    const ERROR_WORKING_SET_QUOTA: i32 = 1453;
    const ERROR_COMMITMENT_LIMIT: i32 = 1455;
    const ERROR_NOT_ENOUGH_QUOTA: i32 = 1816;
    const WSAENOBUFS: i32 = 10055;
    cfg!(windows)
        && matches!(
            code,
            ERROR_NOT_ENOUGH_MEMORY
                | ERROR_OUTOFMEMORY
                | ERROR_NO_SYSTEM_RESOURCES
                | ERROR_WORKING_SET_QUOTA
                | ERROR_COMMITMENT_LIMIT
                | ERROR_NOT_ENOUGH_QUOTA
                | WSAENOBUFS
        )
}

/// From inside the panic hook, on the thread that panicked: sets a flag and
/// wakes the thread that's waiting for it. Only the core's runtime counts, the
/// one with worker threads: a small one that adb requests have
/// (`phone_install`) can fail without it.
fn on_driver_panic(code: Option<i32>) {
    let core = tokio::runtime::Handle::try_current()
        .is_ok_and(|h| h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread);
    if !core {
        return;
    }
    // The first error is the cause; the next worker's panic brings none.
    let _ = CODE.compare_exchange(0, code.unwrap_or(0), Ordering::AcqRel, Ordering::Acquire);
    STOPPED.store(true, Ordering::Release);
    wake();
}

fn wake() {
    if let Some(thread) = WATCHER.get() {
        thread.unpark();
    }
}

/// Starts waiting for the core to stop. Call before the core starts. `reopened`:
/// why the copy before opened this one, which then hears how its core starts.
pub fn watch(data_dir: PathBuf, started: Started, reopened: Option<Why>) {
    WINDOW_SHOWN.store(!started.minimized, Ordering::Relaxed);
    crash::on_io_driver_panic(on_driver_panic);
    let spawned = std::thread::Builder::new()
        .name("core-watch".into())
        .spawn(move || Watch { diag: data_dir.join("diag"), started, resources: false }.run(reopened));
    match spawned {
        Ok(thread) => {
            let _ = WATCHER.set(thread.thread().clone());
            // A core that ended before this line found nobody to wake.
            wake();
        }
        Err(e) => tracing::warn!(error = %e, "NectarLink can't reopen itself if its core stops"),
    }
}

/// Starts the core with `start`. A copy that was `reopened`, or that starts out of sight
/// (`minimized`), tries more than once. One the user opened says at once that it can't.
pub fn start_core<T>(reopened: bool, minimized: bool, start: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let tries = if reopened || minimized { START_TRIES } else { 0 };
    start_trying(tries, START_EVERY, start)
}

fn start_trying<T>(tries: u32, every: Duration, mut start: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut started = start();
    for _ in 0..tries {
        let Err(e) = &started else { break };
        tracing::warn!(error = %e, "can't start the core runtime yet; trying again");
        std::thread::sleep(every);
        started = start();
    }
    started
}

/// The core never started, for the reason `error`, in a copy that wasn't opened by the one
/// before. Call once the interface is up: it says so, and offers Reopen.
pub fn not_started(error: String) {
    let _ = NOT_STARTED.set(error);
    STOPPED.store(true, Ordering::Release);
    wake();
}

/// The interface of a reopened copy is up: from now on it can say how its core
/// started, on the thread that's there already.
pub fn interface_up() {
    mark_interface_up(&INTERFACE_UP, &core_host::host().hub, wake);
}

fn mark_interface_up(
    ready: &AtomicBool,
    hub: &crate::state::Hub,
    wake_watcher: impl Fn() + Send + Sync + 'static,
) {
    let wake_watcher = std::sync::Arc::new(wake_watcher);
    let notify = std::sync::Arc::clone(&wake_watcher);
    // Subscribed first, then one look for what came before that: a change of status between
    // the two would be missed otherwise.
    hub.subscribe(Changes::STATUS, move || {
        notify();
        true
    });
    ready.store(true, Ordering::Release);
    wake_watcher();
}

/// How a reopened copy's core started.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Opened {
    Ready,
    /// It won't start any more, and why.
    Failed(String),
}

/// How it started, once that's known: it may try for a while.
fn opened(status: Option<&CoreStatus>) -> Option<Opened> {
    match status? {
        CoreStatus::Ready { .. } => Some(Opened::Ready),
        CoreStatus::Failed(error) => Some(Opened::Failed(error.clone())),
        // Its page asks what to do about the key; the core goes on after that.
        CoreStatus::Starting
        | CoreStatus::KeyLocked(_)
        | CoreStatus::WaitingForKeyring { .. }
        | CoreStatus::Stopped { .. } => None,
    }
}

/// The main window came on screen or left it.
pub fn note_window(shown: bool) {
    WINDOW_SHOWN.store(shown, Ordering::Relaxed);
}

/// Whether the main window is on screen.
pub fn window_shown() -> bool {
    WINDOW_SHOWN.load(Ordering::Relaxed)
}

/// The user pressed Reopen (any thread).
pub fn reopen() {
    if stopped() {
        ASKED.store(true, Ordering::Release);
        wake();
    }
}

/// Called from `cpp/drawing.cpp`, on the interface's thread, when Qt can't draw a
/// window with the graphics card: NectarLink opens again without it. False when it
/// can't, as nothing waits to do it.
#[cfg_attr(windows, allow(dead_code))]
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn nectarlink_cant_draw() -> bool {
    if WATCHER.get().is_none() {
        return false;
    }
    // Every window that's open says so.
    if !CANT_DRAW.swap(true, Ordering::AcqRel) {
        tracing::error!("the graphics driver gives NectarLink nothing to draw with");
        wake();
    }
    true
}

/// The app has started to quit. With the core stopped, the thread here ends the
/// process if that takes too long: the usual watchdog is a new thread, which the
/// system may not start.
pub fn quitting() {
    QUITTING.store(true, Ordering::Release);
    wake();
}

/// What the waiting thread does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Wait,
    /// Quitting already: only see to it that it ends.
    End,
    /// Open NectarLink again.
    Reopen,
}

fn next(stopped: bool, quitting: bool, asked: bool) -> Next {
    match (stopped, quitting, asked) {
        (false, ..) | (true, false, false) => Next::Wait,
        (true, true, _) => Next::End,
        (true, false, true) => Next::Reopen,
    }
}

/// A core that's gone because it never started ([`not_started`]) didn't stop: opening again
/// by itself would only come to the same.
fn as_it_began(end: End, not_started: Option<&String>) -> End {
    match (end, not_started) {
        (End::Stopped, Some(error)) => End::NotStarted(Why::Asked, error.clone()),
        (end, _) => end,
    }
}

/// Why this copy can't go on.
#[derive(Debug, PartialEq, Eq)]
enum End {
    /// The core stopped.
    Stopped,
    /// Its core won't start. The reason is the one the copy before opened it for, or
    /// [`Why::Asked`] when none did.
    NotStarted(Why, String),
    /// Nothing can be drawn with the graphics card.
    CantDraw,
}

/// Waits until this copy can't go on. In one opened by the copy before, says that
/// it reopened once its core is ready.
fn wait_for_end(reopened: Option<Why>) -> End {
    wait_for_end_with(
        reopened,
        &STOPPED,
        &CANT_DRAW,
        &INTERFACE_UP,
        || core_host::try_host()?.hub.read(|s| opened(s.status.as_ref())),
        |why| {
            if !quitting_now() {
                announce(why);
            }
        },
    )
}

fn wait_for_end_with(
    mut reopened: Option<Why>,
    stopped_flag: &AtomicBool,
    cant_draw: &AtomicBool,
    interface_ready: &AtomicBool,
    current_status: impl Fn() -> Option<Opened>,
    mut on_ready: impl FnMut(Why),
) -> End {
    loop {
        if stopped_flag.load(Ordering::Acquire) {
            return End::Stopped;
        }
        if cant_draw.load(Ordering::Acquire) {
            return End::CantDraw;
        }
        let known = reopened
            .filter(|_| interface_ready.load(Ordering::Acquire))
            .and_then(|why| Some((why, current_status()?)));
        match known {
            Some((why, Opened::Ready)) => {
                reopened = None;
                on_ready(why);
            }
            Some((why, Opened::Failed(error))) => {
                // The same from here on as a core that stopped.
                stopped_flag.store(true, Ordering::Release);
                return End::NotStarted(why, error);
            }
            None => std::thread::park(),
        }
    }
}

/// Whether a reopened copy's core didn't start for want of resources: they were
/// gone when it was opened, or its error says so.
fn still_out_of_resources(why: Why, error: &str) -> bool {
    why == Why::Resources || crash::os_error_code(error).is_some_and(out_of_resources)
}

struct Watch {
    /// The diagnostics folder.
    diag: PathBuf,
    started: Started,
    /// Windows had no resources left when the core stopped.
    resources: bool,
}

impl Watch {
    fn run(mut self, reopened: Option<Why>) {
        let mut end = wait_for_end(reopened);
        if end == End::CantDraw && !quitting_now() {
            self.on_cant_draw();
            // Still here: the phones stay connected, so it goes on without a window.
            end = wait_for_end_with(None, &STOPPED, &AtomicBool::new(false), &INTERFACE_UP, || None, |_| {});
        }
        if !quitting_now() {
            match as_it_began(end, NOT_STARTED.get()) {
                End::NotStarted(why, error) => self.on_failed_start(why, &error),
                End::Stopped | End::CantDraw => self.on_stop(),
            }
        }
        loop {
            match next(stopped(), quitting_now(), ASKED.swap(false, Ordering::AcqRel)) {
                Next::Wait => std::thread::park(),
                Next::End => end_after(QUIT_WITHIN),
                Next::Reopen => {
                    say(self.resources, true);
                    if let Err(e) = self.reopen(Why::Asked) {
                        tracing::error!(error = %e, "couldn't open NectarLink again");
                        say(self.resources, false);
                        crate::bridge::app::show_message(tr!(
                            "CoreStop",
                            "NectarLink couldn't reopen. Quit it, then open it again."
                        ));
                    }
                }
            }
        }
    }

    /// The core has just stopped: opens NectarLink again, or says it stopped.
    fn on_stop(&mut self) {
        self.resources = out_of_resources(CODE.load(Ordering::Acquire));
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let first = by_itself(last_stop(&self.diag, now), now);
        // Unless this one is on disk, the next couldn't tell it isn't the first.
        let noted = note_stop(&self.diag, now)
            .inspect_err(|e| tracing::warn!(error = %e, "can't note that the core stopped"))
            .is_ok();
        // Setup ends this copy itself, and opens the new version.
        let updating = crate::bridge::updater::busy();
        let reopen = first && noted && !updating;
        tracing::error!(
            code = CODE.load(Ordering::Acquire),
            first,
            updating,
            reopen,
            "the core stopped and can't go on"
        );
        say(self.resources, reopen);
        if reopen {
            let why = if self.resources { Why::Resources } else { Why::Other };
            match self.reopen(why) {
                Ok(()) => return,
                Err(e) => tracing::error!(error = %e, "couldn't open NectarLink again; staying open"),
            }
        }
        self.say_stopped();
    }

    /// Nothing shows in this copy's windows: opens NectarLink again, drawn by the
    /// processor. When that doesn't work, a notification says so, and without a tray
    /// icon to quit it from, this copy ends.
    fn on_cant_draw(&self) {
        // Mostly a look for updates, over in a moment. Not in the middle of installing one.
        let asked = Instant::now();
        while crate::bridge::updater::busy() && asked.elapsed() < UPDATE_WITHIN {
            std::thread::sleep(LOOK_EVERY);
        }
        if quitting_now() {
            return;
        }
        let Err(e) = self.reopen(Why::CantDraw) else { return };
        tracing::error!(error = %e, "couldn't open NectarLink again without the graphics card");
        toast::show(own_toast(
            "NectarLink".into(),
            tr!("CoreStop", "NectarLink couldn't reopen. Quit it, then open it again."),
            Vec::new(),
        ));
        if !crate::quit::has_tray() {
            crate::bridge::app::request_quit();
        }
    }

    /// This copy's core doesn't start. It stays open to say
    /// so, and only the user opens another: by itself that could go on all day.
    fn on_failed_start(&mut self, why: Why, error: &str) {
        self.resources = still_out_of_resources(why, error);
        tracing::error!(error, resources = self.resources, "the core of this copy didn't start");
        self.say_stopped();
    }

    /// Says that NectarLink stopped and offers Reopen: in the window, and with a
    /// notification while that's closed.
    fn say_stopped(&self) {
        say(self.resources, false);
        if !WINDOW_SHOWN.load(Ordering::Relaxed) {
            toast::show(stopped_toast(self.resources));
        }
    }

    /// Opens NectarLink again in place of this copy. `Ok` never comes back in
    /// practice: this copy ends within [`Why::quit_within`].
    fn reopen(&self, why: Why) -> Result<(), String> {
        let shown = WINDOW_SHOWN.load(Ordering::Relaxed) || why == Why::Asked || !crate::quit::has_tray();
        self.start_new_copy(why, shown)?;
        tracing::info!(why = why.as_str(), shown, "NectarLink opens again; quitting this copy");
        // Saved first, whatever the interface is doing.
        crate::session_end::save();
        crate::bridge::app::request_quit();
        let asked = Instant::now();
        while !crate::SHUTTING_DOWN.load(Ordering::Acquire) && asked.elapsed() < UI_WITHIN {
            std::thread::sleep(LOOK_EVERY);
        }
        if !crate::SHUTTING_DOWN.load(Ordering::Acquire) {
            tracing::warn!("the interface doesn't quit; finishing recordings from here");
            crate::mirror::finish_recordings(why.recordings_within());
        }
        end_after(why.quit_within().saturating_sub(asked.elapsed()))
    }

    /// Starts the new copy, and waits until it runs.
    fn start_new_copy(&self, why: Why, shown: bool) -> Result<(), String> {
        let ready = self.diag.join(READY_FILE);
        match std::fs::remove_file(&ready) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(format!("the old mark stays: {e}")),
            _ => {}
        }
        let mut command = Command::new(program()?);
        command
            .args(arguments(why, shown, &self.started))
            // Not this app's folder, which an update may want to replace.
            .current_dir(std::env::temp_dir())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // The program itself, not the launcher that sets this; an AppImage sets its own.
        #[cfg(target_os = "linux")]
        if crate::platform::appimage::own().is_none() {
            crate::platform::launch_env::for_own_program(&mut command);
        }
        let mut child = command.spawn().map_err(|e| format!("it didn't start: {e}"))?;
        // Started isn't running: short of resources, Windows can end it before
        // its first line.
        let ended = || !matches!(child.try_wait(), Ok(None));
        let outcome = wait_until_ready(&ready, ended, READY_WITHIN);
        if outcome.is_err() {
            let _ = child.kill();
        }
        outcome
    }
}

fn quitting_now() -> bool {
    QUITTING.load(Ordering::Acquire)
        || crate::SHUTTING_DOWN.load(Ordering::Acquire)
        || crate::bridge::app::is_quit_requested()
}

/// Ends the process after `limit`, unless it has ended before.
fn end_after(limit: Duration) -> ! {
    std::thread::sleep(limit);
    tracing::error!("quitting takes too long, ending the process");
    crash::end_run();
    #[cfg(windows)]
    crate::platform::resources::end_now();
    #[cfg(not(windows))]
    std::process::exit(0)
}

/// Waits for the new copy's mark. `ended` says whether it's gone.
fn wait_until_ready(ready: &Path, mut ended: impl FnMut() -> bool, within: Duration) -> Result<(), String> {
    let until = Instant::now() + within;
    loop {
        if ready.exists() {
            return Ok(());
        }
        if ended() {
            return Err("it ended before it was ready".into());
        }
        if Instant::now() >= until {
            return Err("it wasn't ready in time".into());
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// The new copy can run here, and waits for the old one to end.
pub fn say_ready(data_dir: &Path) {
    let diag = data_dir.join("diag");
    let written = std::fs::create_dir_all(&diag).and_then(|()| std::fs::write(diag.join(READY_FILE), b""));
    if let Err(e) = written {
        tracing::warn!(error = %e, "can't tell the copy that's quitting that this one runs");
    }
}

/// The program to start.
fn program() -> Result<PathBuf, String> {
    #[cfg(target_os = "linux")]
    {
        // An AppImage's own program is in a mount that goes with this copy.
        if let Some(appimage) = crate::platform::appimage::own() {
            return Ok(appimage);
        }
        crate::updater::installed_exe().ok_or_else(|| "Linux doesn't say where this program is".into())
    }
    #[cfg(not(target_os = "linux"))]
    std::env::current_exe().map_err(|e| e.to_string())
}

/// What the new copy is started with.
fn arguments(why: Why, shown: bool, started: &Started) -> Vec<OsString> {
    let mut arguments = vec![OsString::from(REOPENED_ARG), why.as_str().into()];
    if !shown {
        arguments.push("--minimized".into());
    }
    // It starts in another folder.
    let whole = |path: &Path| std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    if let Some(dir) = &started.data_dir {
        arguments.push("--data-dir".into());
        arguments.push(whole(dir).into());
    }
    #[cfg(debug_assertions)]
    if let Some(dir) = &started.qml_from {
        arguments.push(crate::dev_qml::ARG.into());
        arguments.push(whole(dir).into());
    }
    arguments
}

#[derive(Debug, Serialize, Deserialize)]
struct Note {
    /// Seconds since 1970.
    at: u64,
}

/// When the core last stopped. A note that can't be read counts as now: with
/// nothing to go by, it isn't opened again by itself.
fn last_stop(diag: &Path, now: u64) -> Option<u64> {
    match std::fs::read(diag.join(NOTE_FILE)) {
        Ok(bytes) => Some(serde_json::from_slice::<Note>(&bytes).map_or(now, |note| note.at)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(_) => Some(now),
    }
}

fn note_stop(diag: &Path, now: u64) -> io::Result<()> {
    std::fs::create_dir_all(diag)?;
    std::fs::write(diag.join(NOTE_FILE), serde_json::to_vec(&Note { at: now })?)
}

/// Whether it opens again by itself: not when it stopped a short while ago,
/// whichever way the clock was set since.
fn by_itself(last: Option<u64>, now: u64) -> bool {
    last.is_none_or(|last| now.abs_diff(last) >= REOPEN_AGAIN_AFTER.as_secs())
}

/// Shows in the app that the core stopped, and whether it's being opened again.
/// No device is connected any more, whatever was last heard.
fn say(resources: bool, reopening: bool) {
    let Some(host) = core_host::try_host() else { return };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    host.hub.update(|s| {
        s.status = Some(CoreStatus::Stopped { resources, reopening });
        for device in &mut s.devices {
            if !matches!(device.link, nectarlink_core::LinkState::Offline { .. }) {
                device.link = nectarlink_core::LinkState::Offline { last_seen: Some(now) };
            }
        }
        Changes::STATUS | Changes::DEVICES
    });
}

fn own_toast(title: String, body: String, actions: Vec<(String, String)>) -> toast::Toast {
    toast::Toast {
        device: TOAST_GROUP.into(),
        key: TOAST_KEY.into(),
        title,
        body,
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions,
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    }
}

/// Said while the window is closed.
fn stopped_toast(resources: bool) -> toast::Toast {
    let body = if resources {
        tr!("CoreStop", "Windows ran out of system resources. Your phones can't connect until you reopen it.")
    } else {
        tr!("CoreStop", "Your phones can't connect until you reopen it.")
    };
    let reopen = vec![(ACTION_REOPEN.to_owned(), tr!("CoreStop", "Reopen"))];
    own_toast(tr!("CoreStop", "NectarLink stopped"), body, reopen)
}

/// In the new copy: says why NectarLink closed and opened, when it did by itself.
pub fn announce(why: Why) {
    let body = match why {
        // Connection Doctor says why it's slower: a pop-up would come at every start
        // for as long as the driver doesn't work.
        Why::Asked | Why::CantDraw => return,
        Why::Resources => {
            tr!("CoreStop", "Windows ran out of system resources. If it happens again, restart the PC.")
        }
        Why::Other => tr!("CoreStop", "Your phones reconnect on their own."),
    };
    toast::show(own_toast(tr!("CoreStop", "NectarLink reopened itself"), body, Vec::new()));
}

/// `--stop-core-after <seconds>`, in debug builds only: the core stops the way
/// it does when Windows runs out of resources. A debug build of tokio ends the
/// whole process when a worker thread panics outside a task, so here each worker
/// panics inside one, through the same hook and with the same words, and then
/// never runs anything again.
#[cfg(debug_assertions)]
pub const STOP_CORE_ARG: &str = "--stop-core-after";

#[cfg(debug_assertions)]
pub fn stop_core_after(wait: Duration) {
    fn stop_this_worker() {
        const ERROR_NO_SYSTEM_RESOURCES: i32 = 1450;
        let _ = std::panic::catch_unwind(|| {
            let error = io::Error::from_raw_os_error(ERROR_NO_SYSTEM_RESOURCES);
            panic!("unexpected error when polling the I/O driver: {error:?}");
        });
        loop {
            std::thread::park();
        }
    }
    core_host::spawn(async move {
        tokio::time::sleep(wait).await;
        tracing::warn!("stopping the core, as asked on the command line");
        for _ in 0..core_host::WORKER_THREADS {
            core_host::spawn(async { stop_this_worker() });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_opens_again_by_itself_once_in_half_an_hour() {
        const NOW: u64 = 1_800_000_000;
        assert!(by_itself(None, NOW), "never before");
        assert!(!by_itself(Some(NOW), NOW));
        assert!(!by_itself(Some(NOW - 29 * 60), NOW));
        assert!(by_itself(Some(NOW - 30 * 60), NOW));
        // The clock was set back since: a little is still recent, a lot isn't kept against it.
        assert!(!by_itself(Some(NOW + 60), NOW));
        assert!(by_itself(Some(NOW + 86_400), NOW));
    }

    #[test]
    fn the_last_stop_is_kept_and_one_that_cant_be_read_is_recent() {
        let dir = tempfile::tempdir().unwrap();
        let diag = dir.path().join("diag");
        assert_eq!(last_stop(&diag, 50), None);
        note_stop(&diag, 7).unwrap();
        assert_eq!(last_stop(&diag, 50), Some(7));
        std::fs::write(diag.join(NOTE_FILE), b"{\"at\":").unwrap();
        assert_eq!(last_stop(&diag, 50), Some(50));
        note_stop(&diag, 60).unwrap();
        assert_eq!(last_stop(&diag, 70), Some(60));
    }

    #[test]
    fn quitting_comes_before_reopening() {
        for (quitting, asked) in [(false, false), (true, true)] {
            assert_eq!(next(false, quitting, asked), Next::Wait, "nothing to do while the core runs");
        }
        assert_eq!(next(true, false, false), Next::Wait);
        assert_eq!(next(true, false, true), Next::Reopen);
        assert_eq!(next(true, true, true), Next::End);
        assert_eq!(next(true, true, false), Next::End);
    }

    #[test]
    fn a_new_copy_counts_once_it_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let ready = dir.path().join("diag").join(READY_FILE);
        let short = Duration::from_millis(150);
        assert!(wait_until_ready(&ready, || true, short).unwrap_err().contains("ended"));
        assert!(wait_until_ready(&ready, || false, short).unwrap_err().contains("in time"));
        say_ready(dir.path());
        assert!(wait_until_ready(&ready, || true, short).is_ok(), "it said so before it ended");
    }

    #[test]
    fn the_new_copy_gets_this_ones_folder_and_place() {
        let words = |why, shown, started: &Started| -> Vec<String> {
            arguments(why, shown, started).iter().map(|a| a.to_string_lossy().into_owned()).collect()
        };
        let plain = Started::default();
        assert_eq!(words(Why::Resources, true, &plain), [REOPENED_ARG, "resources"]);
        assert_eq!(words(Why::Other, false, &plain), [REOPENED_ARG, "other", "--minimized"]);
        let test = Started { data_dir: Some("test-data".into()), ..Started::default() };
        let args = words(Why::Asked, true, &test);
        assert_eq!(args[..3], [REOPENED_ARG, "asked", "--data-dir"]);
        assert!(Path::new(&args[3]).is_absolute() && args[3].ends_with("test-data"), "{args:?}");
        // What it's given is what it reads.
        let options = crate::bootstrap::parse_options_from(arguments(Why::Resources, false, &test));
        assert_eq!(options.reopened, Some(Why::Resources));
        assert!(options.minimized && options.data_dir.is_some() && options.share.is_none());
        for why in [Why::Resources, Why::Other, Why::Asked, Why::CantDraw] {
            assert_eq!(Why::parse(why.as_str()), why);
        }
    }

    #[test]
    fn it_reopened_only_once_the_core_is_ready() {
        let hub = crate::state::Hub::new();
        let set = |status| {
            hub.update(|s| {
                s.status = Some(status);
                Changes::STATUS
            });
            hub.read(|s| opened(s.status.as_ref()))
        };
        assert_eq!(hub.read(|s| opened(s.status.as_ref())), None, "before the core");
        // However long it tries, and while the user decides about a key.
        assert_eq!(set(CoreStatus::Starting), None);
        assert_eq!(set(CoreStatus::KeyLocked("no".into())), None);
        let waiting = CoreStatus::WaitingForKeyring { message: "no".into(), may_start_over: true };
        assert_eq!(set(waiting), None);
        assert_eq!(set(CoreStatus::Starting), None);
        let device_id = nectarlink_core::DeviceId([1; 32]);
        assert_eq!(set(CoreStatus::Ready { device_id, name: "PC".into() }), Some(Opened::Ready));
    }

    #[test]
    fn a_reopened_copy_whose_core_fails_says_that_it_stopped() {
        let error = "network: no buffer space (os error 10055)";
        assert_eq!(opened(Some(&CoreStatus::Failed(error.into()))), Some(Opened::Failed(error.into())));
        assert_eq!(opened(Some(&CoreStatus::Stopped { resources: true, reopening: false })), None, "said");
        // The same words as when it stopped.
        assert!(still_out_of_resources(Why::Resources, "database is locked"));
        assert_eq!(still_out_of_resources(Why::Asked, error), cfg!(windows));
        assert!(!still_out_of_resources(Why::Asked, "address in use (os error 10048)"));
        assert!(!still_out_of_resources(Why::Other, "database is locked"));
        let toast = stopped_toast(true);
        assert_eq!(toast.title, "NectarLink stopped");
        assert_eq!(toast.actions[0].0, ACTION_REOPEN);
        // From there only the user's Reopen opens another.
        assert_eq!(next(true, false, false), Next::Wait);
    }

    #[test]
    fn a_core_that_cant_start_yet_is_tried_again_out_of_sight() {
        let after = |fails: u32, tries: u32| {
            let mut asked = 0;
            let started = start_trying(tries, Duration::ZERO, || {
                asked += 1;
                if asked > fails { Ok(()) } else { Err(io::Error::other("no system resources")) }
            });
            (started.is_ok(), asked)
        };
        assert_eq!(after(0, START_TRIES), (true, 1));
        assert_eq!(after(START_TRIES, START_TRIES), (true, START_TRIES + 1), "it passed");
        assert_eq!(after(u32::MAX, START_TRIES), (false, START_TRIES + 1), "it didn't");
        // Opened by the user, it doesn't keep them waiting before it says so.
        let mut asked = 0;
        let started = start_core(false, false, || {
            asked += 1;
            Err::<(), _>(io::Error::other("no system resources"))
        });
        assert!(started.is_err());
        assert_eq!(asked, 1);
    }

    #[test]
    fn a_core_that_never_started_isnt_one_that_stopped() {
        let error = "no buffer space (os error 10055)".to_owned();
        assert_eq!(as_it_began(End::Stopped, Some(&error)), End::NotStarted(Why::Asked, error));
        // One that ran opens again by itself, the first time.
        assert_eq!(as_it_began(End::Stopped, None), End::Stopped);
    }

    #[test]
    fn only_a_copy_opened_by_itself_checks_the_runtime_first() {
        let none_left = || Err(io::Error::other("no system resources"));
        assert!(Why::Resources.before_ready(none_left).is_err());
        assert!(Why::Other.before_ready(none_left).is_err());
        assert!(Why::Other.before_ready(|| Ok(())).is_ok());
        assert!(Why::Asked.before_ready(|| panic!("not checked")).is_ok());
    }

    #[test]
    fn only_running_out_is_called_that() {
        for code in [1450, 10055, 1455] {
            assert_eq!(out_of_resources(code), cfg!(windows), "{code}");
        }
        for code in [0, 5, 6, 10054] {
            assert!(!out_of_resources(code), "{code}");
        }
    }

    /// The new copy waits longer than this one may take to end.
    #[test]
    fn the_new_copy_outwaits_the_old_one() {
        for why in [Why::Resources, Why::Other, Why::Asked, Why::CantDraw] {
            assert!(READY_WITHIN + why.quit_within() < OLD_COPY_TAKES, "{why:?}");
            assert!(UI_WITHIN + why.recordings_within() < why.quit_within(), "{why:?}");
        }
        // With the core running, quitting itself waits this long for them (`main`).
        assert!(UI_WITHIN + crate::mirror::SAVE_WAIT + DEADLINE < Why::CantDraw.quit_within());
        // And makes up its mind while this one still waits to hear it.
        assert!(crate::bootstrap::ANSWER_WITHIN * 2 < READY_WITHIN);
    }

    #[test]
    fn interface_up_wakes_watcher_when_status_was_already_failed_or_ready() {
        use std::sync::{Arc, mpsc};

        // Case 1: CoreStatus::Failed was set before `interface_up` (e.g. `start_without_core`).
        let stopped_flag = Arc::new(AtomicBool::new(false));
        let ready_flag = Arc::new(AtomicBool::new(false));
        let hub = crate::state::Hub::new();
        hub.update(|s| {
            s.status = Some(CoreStatus::Failed("no resources".into()));
            Changes::STATUS
        });
        let (tx, rx) = mpsc::channel();
        let watcher = std::thread::spawn({
            let stopped_flag = Arc::clone(&stopped_flag);
            let ready_flag = Arc::clone(&ready_flag);
            let hub = Arc::clone(&hub);
            move || {
                let res = wait_for_end_with(
                    Some(Why::Resources),
                    &stopped_flag,
                    &AtomicBool::new(false),
                    &ready_flag,
                    || hub.read(|s| opened(s.status.as_ref())),
                    |_| {},
                );
                let _ = tx.send(res);
            }
        });
        // Give the watcher a moment to park while `ready_flag` is still false.
        std::thread::sleep(Duration::from_millis(20));
        let handle = watcher.thread().clone();
        mark_interface_up(&ready_flag, &hub, move || handle.unpark());
        let outcome = rx
            .recv_timeout(Duration::from_secs(2))
            .expect("interface_up must wake watcher when Failed was set beforehand");
        assert_eq!(outcome, End::NotStarted(Why::Resources, "no resources".into()));
        assert!(stopped_flag.load(Ordering::Acquire));
        watcher.join().unwrap();

        // Case 2: CoreStatus::Ready was set before `interface_up`.
        let stopped_flag = Arc::new(AtomicBool::new(false));
        let ready_flag = Arc::new(AtomicBool::new(false));
        let hub = crate::state::Hub::new();
        hub.update(|s| {
            s.status =
                Some(CoreStatus::Ready { device_id: nectarlink_core::DeviceId([2; 32]), name: "PC".into() });
            Changes::STATUS
        });
        let (announced_tx, announced_rx) = mpsc::channel();
        let watcher = std::thread::spawn({
            let stopped_flag = Arc::clone(&stopped_flag);
            let ready_flag = Arc::clone(&ready_flag);
            let hub = Arc::clone(&hub);
            move || {
                wait_for_end_with(
                    Some(Why::Other),
                    &stopped_flag,
                    &AtomicBool::new(false),
                    &ready_flag,
                    || hub.read(|s| opened(s.status.as_ref())),
                    |why| {
                        let _ = announced_tx.send(why);
                    },
                )
            }
        });
        std::thread::sleep(Duration::from_millis(20));
        let handle = watcher.thread().clone();
        mark_interface_up(&ready_flag, &hub, move || handle.unpark());
        let why = announced_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("interface_up must wake watcher when Ready was set beforehand");
        assert_eq!(why, Why::Other);
        stopped_flag.store(true, Ordering::Release);
        watcher.thread().unpark();
        assert_eq!(watcher.join().unwrap(), End::Stopped);
    }

    #[test]
    fn a_window_that_cant_be_drawn_ends_the_wait_and_a_stopped_core_comes_first() {
        let wait = |stopped: bool, cant_draw: bool| {
            wait_for_end_with(
                None,
                &AtomicBool::new(stopped),
                &AtomicBool::new(cant_draw),
                &AtomicBool::new(true),
                || None,
                |_| {},
            )
        };
        assert_eq!(wait(false, true), End::CantDraw);
        assert_eq!(wait(true, true), End::Stopped);
    }

    #[test]
    fn with_nothing_to_open_it_again_qt_ends_the_app_as_before() {
        assert!(!nectarlink_cant_draw(), "no copy waits for it here");
    }
}
