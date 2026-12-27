// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! adb commands on the selected phone (#1733): what the user types on the adb page, or
//! saved there for a rule, run by this PC's own adb on that phone and no other.
//!
//! Off until it's turned on in Settings › Connection. Only the page and the rules made in
//! Settings get here: there's no action for agents, nothing in the local API, the CLI or
//! the protocol, and the Deck has none, since a phone, an agent or another program can
//! press its tiles. A settings file carries neither the switch nor the saved commands.
//!
//! Before each command the phone's own app has to say through adb that it's the phone
//! chosen here ([`nectarlink_core::Node::adb_phone`]). One command at a time runs on a
//! phone. What's typed and what it prints is never logged, and only the saved commands
//! are kept on the disk.

use std::{
    collections::HashMap,
    fmt,
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use nectarlink_core::{AdbPhone, DeviceId, ForwardOwner, NodeEvent, ProvedAdb};
use nectarlink_desktop_logic::adb_command::{self, AdbCommand, Control, Ended, Output, Refusal, Update};
use serde::{Deserialize, Serialize};

use crate::{core_host, i18n::tr, phone_install::block_on, settings, state::Changes};

/// The most commands kept.
pub const MAX_SAVED: usize = 50;
/// The longest name one can have, in characters.
const MAX_NAME: usize = 60;
/// Commands the up arrow brings back, for as long as the app runs.
const MAX_HISTORY: usize = 50;
/// How often adb's list is looked at while the page is open.
const LOOK_EVERY: Duration = Duration::from_secs(2);
/// How often a phone that didn't prove itself is asked again while that list stays the same.
const ASK_AGAIN: Duration = Duration::from_secs(30);

/// A command saved on the page, in the settings file.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedAdbCommand {
    /// Never used again once it's removed: a rule names it.
    pub id: String,
    pub name: String,
    /// As typed after `adb`.
    pub command: String,
}

impl fmt::Debug for SavedAdbCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SavedAdbCommand").field("id", &self.id).finish_non_exhaustive()
    }
}

/// Who started a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    /// The page: it ends when the page closes.
    Page,
    /// A rule in Settings › Shortcuts and rules: it runs whether the page is open or not.
    Rule,
}

/// How the last command ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Last {
    #[default]
    Nothing,
    Exit(Option<i32>),
    Stopped,
    /// It never ran, and why.
    Failed(String),
}

struct Run {
    control: Control,
    by: By,
    /// adb has started; until then the phone is asked who it is.
    started: AtomicBool,
}

#[derive(Default)]
struct Phone {
    run: Option<Arc<Run>>,
    /// Which command the output and `last` are of, counted over all phones; 0 for none.
    number: u64,
    last: Last,
    output: Arc<Mutex<Output>>,
    /// The connection it proved itself over, and what adb last knew of it.
    proved: Option<ProvedAdb>,
    found: Option<AdbPhone>,
}

impl Phone {
    /// `run` starts: what the one before it printed goes. Where its own output goes.
    fn begin(&mut self, run: Arc<Run>) -> Arc<Mutex<Output>> {
        static RUNS: AtomicU64 = AtomicU64::new(0);
        self.run = Some(run);
        self.number = RUNS.fetch_add(1, Ordering::Relaxed) + 1;
        self.last = Last::Nothing;
        lock(&self.output).clear();
        self.output.clone()
    }
}

/// What the page shows of a phone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct View {
    /// Another number for each command: one can start and end before the page looks, with
    /// the same result as the one before it.
    pub number: u64,
    pub running: bool,
    pub started: bool,
    pub last: Last,
    /// The output's beginning is gone.
    pub cut: bool,
}

static PHONES: LazyLock<Mutex<HashMap<DeviceId, Phone>>> = LazyLock::new(Mutex::default);
static HISTORY: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// The phone the open page is for, and a number for each time that changed.
static WATCHED: Mutex<(u64, Option<DeviceId>)> = Mutex::new((0, None));
/// The app is quitting: nothing starts any more.
static ENDING: AtomicBool = AtomicBool::new(false);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn changed() {
    if let Some(host) = core_host::try_host() {
        host.hub.changed(Changes::ADB_COMMANDS);
    }
}

/// Whether the user turned adb commands on.
pub fn enabled() -> bool {
    settings::adb_commands()
}

/// Turns adb commands on or off. Off, what runs is stopped and what it printed is gone.
pub fn set_enabled(on: bool) {
    settings::set_adb_commands(on);
    save_settings(move |s| s.adb_commands = on);
    if !on {
        for (_, phone) in lock(&PHONES).drain() {
            stop_run(&phone);
        }
        lock(&HISTORY).clear();
    }
    changed();
}

fn save_settings(change: impl FnOnce(&mut settings::Settings)) {
    if let Err(e) = settings::Settings::update(&core_host::host().data_dir, change) {
        tracing::warn!(error = %e, "couldn't save the adb commands' settings");
    }
}

// ---- Saved commands ----

/// Saves `line` as `name`, or by itself without one. The reason it can't be saved, if any.
pub fn save(name: &str, line: &str) -> Result<(), String> {
    let line = line.trim_start();
    adb_command::parse(line, cfg!(windows)).map_err(|refusal| refusal_text(&refusal))?;
    let mut saved = settings::adb_saved_commands();
    if saved.len() >= MAX_SAVED {
        return Err(tr!("AdbCommands", "%1 commands are saved already. Remove one first.", MAX_SAVED));
    }
    let name = match name.trim() {
        "" => line,
        name => name,
    };
    saved.push(SavedAdbCommand {
        id: format!("adb-{:016x}", rand::random::<u64>()),
        name: name.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect(),
        command: line.to_owned(),
    });
    keep_saved(saved);
    Ok(())
}

pub fn remove(id: &str) {
    let mut saved = settings::adb_saved_commands();
    saved.retain(|command| command.id != id);
    keep_saved(saved);
}

fn keep_saved(saved: Vec<SavedAdbCommand>) {
    settings::set_adb_saved_commands(saved.clone());
    save_settings(move |s| s.adb_saved_commands = saved);
    changed();
}

// ---- Running ----

/// Runs `line` on `phone`, from the page. What's wrong with it, if anything.
pub fn run(phone: DeviceId, line: &str) -> Result<(), String> {
    let line = line.trim_start();
    start(phone, line, By::Page, None)?;
    let mut history = lock(&HISTORY);
    history.retain(|old| old != line);
    history.push(line.to_owned());
    let over = history.len().saturating_sub(MAX_HISTORY);
    history.drain(..over);
    Ok(())
}

/// What is told when a command really starts, once the phone was found and proved itself.
type OnStart = Box<dyn FnOnce() + Send>;

/// Runs the saved command `id` on `phone`, for a rule, and calls `on_start` if it gets to run:
/// finding the phone comes first, and can fail. The error is for the log: it says nothing of
/// the command.
pub fn run_saved(phone: &DeviceId, id: &str, on_start: OnStart) -> Result<(), String> {
    if !enabled() {
        return Err("adb commands are off".into());
    }
    let saved = settings::adb_saved_commands().into_iter().find(|command| command.id == id);
    let saved = saved.ok_or("the saved adb command is gone")?;
    start(*phone, &saved.command, By::Rule, Some(on_start))
        .map_err(|_| "the saved adb command can't run now".into())
}

/// The commands typed since the app started, the oldest first.
pub fn history() -> Vec<String> {
    lock(&HISTORY).clone()
}

fn start(phone: DeviceId, line: &str, by: By, on_start: Option<OnStart>) -> Result<(), String> {
    let command = adb_command::parse(line, cfg!(windows)).map_err(|refusal| refusal_text(&refusal))?;
    let run = Arc::new(Run { control: Control::default(), by, started: AtomicBool::new(false) });
    let output = {
        let mut phones = lock(&PHONES);
        // Under the lock: turning it off, or quitting, stops what's in the list after this.
        if !enabled() || ENDING.load(Ordering::Acquire) {
            return Err(tr!("AdbCommands", "adb commands are off in Settings."));
        }
        let entry = phones.entry(phone).or_default();
        if entry.run.is_some() {
            return Err(tr!("AdbCommands", "A command is already running on this phone. Stop it first."));
        }
        entry.begin(run.clone())
    };
    changed();
    let working = run.clone();
    // It lives as long as the command: on Linux adb ends with it.
    let thread = nectarlink_core::threads::spawn("adb-command", move || {
        let last = work(phone, &command, &working, &output, on_start);
        lock(&output).end();
        ended(phone, &working, last);
    });
    if thread.is_none() {
        ended(phone, &run, Last::Failed(tr!("AdbCommands", "This PC couldn't start the command.")));
    }
    Ok(())
}

fn ended(phone: DeviceId, run: &Arc<Run>, last: Last) {
    // How, but never what.
    match &last {
        Last::Exit(code) => tracing::info!(peer = %phone.short(), ?code, "an adb command ended"),
        Last::Stopped => tracing::info!(peer = %phone.short(), "an adb command was stopped"),
        Last::Failed(_) => tracing::info!(peer = %phone.short(), "an adb command didn't run"),
        Last::Nothing => {}
    }
    if let Some(entry) = lock(&PHONES).get_mut(&phone)
        && entry.run.as_ref().is_some_and(|now| Arc::ptr_eq(now, run))
    {
        entry.run = None;
        entry.last = last;
    }
    changed();
}

/// Finds the phone, has it prove itself, and runs `command` on it to its end.
fn work(
    phone: DeviceId,
    command: &AdbCommand,
    run: &Arc<Run>,
    output: &Arc<Mutex<Output>>,
    on_start: Option<OnStart>,
) -> Last {
    let (adb, proved) = match ready(phone, command, &run.control) {
        Ok(ready) => ready,
        Err(last) => return last,
    };
    if run.control.is_stopped() {
        return Last::Stopped;
    }
    tracing::info!(peer = %phone.short(), by = ?run.by, wireless = proved.wireless, "running an adb command");
    run.started.store(true, Ordering::Release);
    changed();
    if let Some(started) = on_start {
        started();
    }
    let args = adb_command::full_args(proved.server, proved.transport, command);
    let into = output.clone();
    // The page reads it on its own time, so a flood of output asks nothing of the window.
    match adb_command::run(&adb, &args, &folder(), &run.control, move |bytes| lock(&into).push(bytes)) {
        Ok(Ended::Exit(code)) => Last::Exit(code),
        Ok(Ended::Stopped) => Last::Stopped,
        Err(e) => {
            tracing::warn!(kind = ?e.kind(), "couldn't run adb");
            Last::Failed(tr!("AdbCommands", "This PC couldn't run adb."))
        }
    }
}

/// All that comes before `command` runs: the adb to run it with, and the phone that proved
/// itself. Else how it ended without running; a stop ends it at any point.
fn ready(phone: DeviceId, command: &AdbCommand, control: &Control) -> Result<(PathBuf, ProvedAdb), Last> {
    let or_why = |found: AdbPhone| match found {
        AdbPhone::Ready(proved) => Ok(proved),
        found => Err(Last::Failed(status(Some(&found), &name_of(phone)).text)),
    };
    let proved = or_why(find(phone, control)?)?;
    let Some(adb) = nectarlink_core::locate_adb() else {
        return Err(Last::Failed(status(Some(&AdbPhone::NoServer), &name_of(phone)).text));
    };
    same_version(&adb, &proved, control)?;
    if let Some(local) = &command.forward {
        may_forward(&proved, local, control)?;
    }
    // Those took a moment: the connection it proved itself over is still there, or it proves
    // itself over the one it has now.
    let now = match core_host::node() {
        Some(node) => unless_stopped(control, node.adb_phone(phone, Some(&proved), false))?,
        None => AdbPhone::NoServer,
    };
    Ok((adb, or_why(now)?))
}

/// What adb has of `phone` now, asked anew.
fn find(phone: DeviceId, control: &Control) -> Result<AdbPhone, Last> {
    if !core_host::adb_enabled() {
        return Ok(AdbPhone::Off);
    }
    let Some(node) = core_host::node() else { return Ok(AdbPhone::NoServer) };
    let mut found = unless_stopped(control, node.adb_phone(phone, None, true))?;
    if found == AdbPhone::NoServer && nectarlink_core::locate_adb().is_some() {
        aside(control, || nectarlink_core::start_adb_server(nectarlink_core::configured_adb_server()))?;
        found = unless_stopped(control, node.adb_phone(phone, None, true))?;
    }
    keep_found(phone, &found);
    Ok(found)
}

/// What `asking` gives, or [`Last::Stopped`] as soon as the command is stopped.
fn unless_stopped<T>(control: &Control, asking: impl Future<Output = T>) -> Result<T, Last> {
    block_on(async {
        tokio::select! {
            biased;
            () = stopped(control) => Err(Last::Stopped),
            answer = asking => Ok(answer),
        }
    })
}

/// The same for a `job` that blocks: a thread of its own does it, and ends by itself after a
/// stop. `None` when this PC couldn't start one.
fn aside<T: Send + 'static>(
    control: &Control,
    job: impl FnOnce() -> T + Send + 'static,
) -> Result<Option<T>, Last> {
    let (done, answer) = tokio::sync::oneshot::channel();
    nectarlink_core::threads::spawn("adb-check", move || {
        let _ = done.send(job());
    });
    unless_stopped(control, async { answer.await.ok() })
}

async fn stopped(control: &Control) {
    while !control.is_stopped() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Whether the program at `adb` is of the version of the server it would talk to. Of
/// another one, it would stop that server and start its own, under every other program
/// that uses adb, and under NectarLink's cable connections.
fn same_version(adb: &Path, phone: &ProvedAdb, control: &Control) -> Result<(), Last> {
    /// The last program asked: its path, when it was changed, and its version.
    static ASKED: Mutex<Option<(PathBuf, Option<SystemTime>, u32)>> = Mutex::new(None);
    let changed = std::fs::metadata(adb).and_then(|m| m.modified()).ok();
    let known = lock(&ASKED).as_ref().filter(|(p, at, _)| p == adb && *at == changed).map(|(_, _, v)| *v);
    let program = match known {
        Some(version) => version,
        None => {
            let program = adb.to_owned();
            let version = aside(control, move || nectarlink_adb::program_version(&program))?
                .flatten()
                .ok_or_else(|| Last::Failed(tr!("AdbCommands", "This PC couldn't run adb.")))?;
            *lock(&ASKED) = Some((adb.to_owned(), changed, version));
            version
        }
    };
    let server = unless_stopped(control, nectarlink_adb::server_version(phone.server))?
        .map_err(|_| Last::Failed(tr!("AdbCommands", "adb isn't answering. Try again in a moment.")))?;
    if program == server {
        return Ok(());
    }
    Err(Last::Failed(tr!(
        "AdbCommands",
        "The adb running on this PC is another version than the one NectarLink found, and running this would \
         restart it. Close the other app that uses adb, or make both the same version."
    )))
}

/// Whether a forward on `local` leaves NectarLink's own and other devices' alone.
fn may_forward(phone: &ProvedAdb, local: &str, control: &Control) -> Result<(), Last> {
    let Some(node) = core_host::node() else {
        return Err(Last::Failed(tr!("AdbCommands", "NectarLink isn't ready yet.")));
    };
    let why = match unless_stopped(control, node.adb_forward_owner(phone, local))? {
        Ok(None) => return Ok(()),
        Ok(Some(ForwardOwner::NectarLink)) => {
            tr!("AdbCommands", "NectarLink's own cable connection uses that port. Choose another.")
        }
        Ok(Some(ForwardOwner::OtherDevice)) => {
            tr!("AdbCommands", "That port is forwarded to another device. Choose another.")
        }
        Err(_) => tr!("AdbCommands", "adb isn't answering. Try again in a moment."),
    };
    Err(Last::Failed(why))
}

/// Where a file goes that's pulled without saying where: Downloads, else the home folder.
pub fn folder() -> PathBuf {
    [dirs::download_dir(), dirs::home_dir()]
        .into_iter()
        .flatten()
        .find(|dir| dir.is_dir())
        .unwrap_or_else(std::env::temp_dir)
}

fn stop_run(phone: &Phone) {
    if let Some(run) = &phone.run {
        run.control.stop();
    }
}

/// Stops what runs on `phone`, whoever started it.
pub fn stop(phone: &DeviceId) {
    if let Some(phone) = lock(&PHONES).get(phone) {
        stop_run(phone);
    }
}

/// The page closed: what it started stops, and phones aren't looked for any more.
pub fn leave() {
    watch(None);
    for phone in lock(&PHONES).values() {
        if phone.run.as_ref().is_some_and(|run| run.by == By::Page) {
            stop_run(phone);
        }
    }
}

/// The app is quitting: everything ends, and nothing starts any more.
pub fn shutdown() {
    ENDING.store(true, Ordering::Release);
    lock(&WATCHED).1 = None;
    lock(&PHONES).values().for_each(stop_run);
}

pub fn on_event(event: &NodeEvent) {
    // Unpaired: it's nobody's phone any more.
    if let NodeEvent::DeviceRemoved(phone) = event
        && let Some(phone) = lock(&PHONES).remove(phone)
    {
        stop_run(&phone);
    }
}

// ---- What the page shows ----

pub fn view(phone: &DeviceId) -> View {
    lock(&PHONES).get(phone).map_or_else(View::default, |phone| View {
        number: phone.number,
        running: phone.run.is_some(),
        started: phone.run.as_ref().is_some_and(|run| run.started.load(Ordering::Acquire)),
        last: phone.last.clone(),
        cut: lock(&phone.output).is_cut(),
    })
}

fn output<T>(phone: &DeviceId, read: impl FnOnce(&mut Output) -> T) -> Option<T> {
    let output = lock(&PHONES).get(phone)?.output.clone();
    let mut output = lock(&output);
    Some(read(&mut output))
}

/// All that's kept of what the last command printed; [`output_update`] goes on from here.
pub fn whole_output(phone: &DeviceId) -> String {
    output(phone, Output::whole).unwrap_or_default()
}

/// What came since the page last asked, and whether the output's beginning is gone.
pub fn output_update(phone: &DeviceId) -> (Update, bool) {
    output(phone, |output| (output.update(), output.is_cut())).unwrap_or_default()
}

/// The same text as [`whole_output`], for the clipboard.
pub fn output_text(phone: &DeviceId) -> String {
    output(phone, |output| output.text().to_owned()).unwrap_or_default()
}

/// Empties the output. What runs goes on.
pub fn clear(phone: &DeviceId) {
    output(phone, Output::clear);
    if let Some(phone) = lock(&PHONES).get_mut(phone)
        && phone.run.is_none()
    {
        phone.last = Last::Nothing;
    }
    changed();
}

/// Whether adb reaches a phone, and what to do when it doesn't.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// "ready", "looking" or "todo".
    pub kind: &'static str,
    pub text: String,
    /// What a button offers: "install" (Settings › Install on a phone, which gets adb),
    /// "connection" (Settings › Connection), or nothing.
    pub action: &'static str,
}

/// What the page says about `phone` now.
pub fn status_of(phone: DeviceId) -> Status {
    let found = if core_host::adb_enabled() {
        lock(&PHONES).get(&phone).and_then(|phone| phone.found.clone())
    } else {
        Some(AdbPhone::Off)
    };
    status(found.as_ref(), &name_of(phone))
}

fn name_of(phone: DeviceId) -> String {
    core_host::try_host().and_then(|host| host.hub.read(|s| s.name_of(&phone))).unwrap_or_default()
}

fn status(found: Option<&AdbPhone>, name: &str) -> Status {
    let todo = |text: String| Status { kind: "todo", text, action: "" };
    match found {
        None => {
            Status { kind: "looking", text: tr!("AdbCommands", "Looking for %1 in adb…", name), action: "" }
        }
        Some(AdbPhone::Ready(proved)) => Status {
            kind: "ready",
            text: if proved.wireless {
                tr!("AdbCommands", "%1 is connected to adb by Wi-Fi", name)
            } else {
                tr!("AdbCommands", "%1 is connected to adb by USB", name)
            },
            action: "",
        },
        Some(AdbPhone::Off) => Status {
            action: "connection",
            ..todo(tr!(
                "AdbCommands",
                "NectarLink isn't using adb. Turn on Use USB debugging in Settings, then restart NectarLink."
            ))
        },
        Some(AdbPhone::NoServer) if nectarlink_core::locate_adb().is_none() => Status {
            action: "install",
            ..todo(tr!("AdbCommands", "This PC has no adb yet. Install on a phone, in Settings, gets it."))
        },
        Some(AdbPhone::NoServer) => {
            todo(tr!("AdbCommands", "adb isn't answering. NectarLink is starting it."))
        }
        Some(AdbPhone::Unauthorized) => todo(tr!(
            "AdbCommands",
            "A phone hasn't allowed this PC yet. Unlock %1 and allow USB debugging when it asks.",
            name
        )),
        Some(AdbPhone::NoPermissions) => todo(tr!(
            "AdbCommands",
            "Linux doesn't let you use the phone's USB connection. Install your distribution's Android udev \
             rules, then plug the phone in again."
        )),
        Some(AdbPhone::NoAnswer) => todo(tr!(
            "AdbCommands",
            "adb reaches a phone, but NectarLink on it didn't say which one it is. Unlock %1 and open \
             NectarLink on it.",
            name
        )),
        Some(AdbPhone::OlderApp) => todo(tr!(
            "AdbCommands",
            "NectarLink on %1 is too old to show adb which phone it is. Update it.",
            name
        )),
        Some(AdbPhone::OldAdb) => todo(tr!(
            "AdbCommands",
            "The adb running on this PC is too old for this page. Update Android's platform-tools, then \
             restart this PC."
        )),
        Some(AdbPhone::Offline) => todo(tr!(
            "AdbCommands",
            "The phone doesn't answer adb. Unplug it and plug it in again, or turn Wireless debugging off and on."
        )),
        Some(AdbPhone::WirelessRefused) => todo(tr!(
            "AdbCommands",
            "Wireless debugging is on, but adb on this PC isn't paired with %1. Pair them once with adb pair in a \
             terminal, or use a cable.",
            name
        )),
        Some(AdbPhone::NotThere) => todo(tr!(
            "AdbCommands",
            "adb doesn't see %1. In its Developer options, turn on USB debugging and plug it in, or turn on \
             Wireless debugging.",
            name
        )),
    }
}

/// Why a command isn't run, for the page.
fn refusal_text(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Empty => tr!("AdbCommands", "Type a command, such as shell getprop."),
        Refusal::TooLong => tr!("AdbCommands", "That command is too long."),
        Refusal::OpenQuote => tr!("AdbCommands", "A quote is opened and never closed."),
        Refusal::BadCharacter => tr!("AdbCommands", "It has a character that can't be sent."),
        Refusal::Option(option) => tr!(
            "AdbCommands",
            "Start with the command, not %1. NectarLink chooses the phone and the adb server itself.",
            option
        ),
        Refusal::Server(word) => {
            tr!(
                "AdbCommands",
                "%1 isn't run here: NectarLink and other apps share this PC's adb server.",
                word
            )
        }
        Refusal::Connection(word) => {
            tr!(
                "AdbCommands",
                "%1 isn't run here: it changes which phones adb is connected to, or how.",
                word
            )
        }
        Refusal::Keys(word) => tr!("AdbCommands", "%1 isn't run here: it's about adb's own keys.", word),
        Refusal::OpenShell => {
            tr!("AdbCommands", "This page runs one command, not a terminal. Type what to run after it.")
        }
        Refusal::AllForwards => tr!(
            "AdbCommands",
            "This would remove every device's forwards, NectarLink's cable connection too. Remove one by its port."
        ),
        Refusal::TunnelPort => {
            tr!("AdbCommands", "NectarLink on the phone uses that port for the cable. Choose another.")
        }
        Refusal::Incremental => {
            tr!(
                "AdbCommands",
                "An incremental install goes on after the command ends. Leave out --incremental."
            )
        }
        Refusal::Unknown(word) => tr!("AdbCommands", "%1 isn't a command this page runs.", word),
    }
}

// ---- Looking for the phone ----

fn keep_found(phone: DeviceId, found: &AdbPhone) {
    {
        let mut phones = lock(&PHONES);
        // Turned off or unpaired meanwhile: nothing is kept.
        if !enabled() {
            return;
        }
        let entry = phones.entry(phone).or_default();
        if entry.found.as_ref() == Some(found) {
            return;
        }
        entry.proved = if let AdbPhone::Ready(proved) = found { Some(proved.clone()) } else { None };
        entry.found = Some(found.clone());
    }
    changed();
}

/// Keeps `phone`'s place in adb up to date for the open page; `None` when it closed.
pub fn watch(phone: Option<DeviceId>) {
    let mark = {
        let mut watched = lock(&WATCHED);
        watched.0 += 1;
        watched.1 = phone.filter(|_| !ENDING.load(Ordering::Acquire));
        watched.0
    };
    if let Some(phone) = phone {
        core_host::spawn(look(phone, mark));
    }
}

async fn look(phone: DeviceId, mark: u64) {
    // What adb listed when the phone was last looked for, and when that was.
    let mut asked: Option<(Vec<nectarlink_adb::AdbDevice>, Instant)> = None;
    let mut started: Option<Instant> = None;
    while *lock(&WATCHED) == (mark, Some(phone)) {
        if enabled()
            && core_host::adb_enabled()
            && let Some(node) = core_host::node()
        {
            let server = nectarlink_core::configured_adb_server();
            let listed = nectarlink_adb::list_devices(server).await;
            if listed.is_err() && started.is_none_or(|at| at.elapsed() >= ASK_AGAIN) {
                // As NectarLink does by itself, once a minute; here someone is waiting.
                started = Some(Instant::now());
                let _ = tokio::task::spawn_blocking(move || nectarlink_core::start_adb_server(server)).await;
            }
            let listed = listed.unwrap_or_default();
            // Asking takes the phone a moment: only when something may have changed.
            let due = asked.as_ref().is_none_or(|(then, at)| *then != listed || at.elapsed() >= ASK_AGAIN);
            if due {
                let proved = lock(&PHONES).get(&phone).and_then(|entry| entry.proved.clone());
                let found = node.adb_phone(phone, proved.as_ref(), true).await;
                if *lock(&WATCHED) != (mark, Some(phone)) {
                    return;
                }
                keep_found(phone, &found);
                asked = Some((listed, Instant::now()));
            }
        }
        tokio::time::sleep(LOOK_EVERY).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The files under `dir`, as one text.
    fn sources(dir: &str) -> String {
        let mut out = String::new();
        let mut dirs = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join(dir)];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push_str(&std::fs::read_to_string(&path).unwrap());
                }
            }
        }
        out
    }

    // Everything another program, an agent, a phone or another PC can reach goes through
    // these. None of them knows the module, or the settings it keeps.
    #[test]
    fn nothing_but_the_page_and_the_rules_gets_here() {
        let mut outside = sources("src/local_api");
        outside.push_str(&sources("../../core/nectarlink-actions/src"));
        outside.push_str(&sources("../../core/nectarlink-mcp/src"));
        outside.push_str(&sources("../../core/nectarlink-cli/src/commands"));
        outside.push_str(&sources("src/bootstrap"));
        for file in ["agents.rs", "deck.rs", "web_share.rs", "remote.rs", "send_to.rs", "launch.rs"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(file);
            outside.push_str(&std::fs::read_to_string(&path).unwrap());
        }
        assert!(outside.len() > 100_000, "read something");
        for name in ["adb_commands", "adb_command", "adb_saved_commands", "adbCommands", "AdbCommand"] {
            assert!(!outside.contains(name), "{name} is within reach of something other than the page");
        }
    }

    /// Two commands that each ended before the page looked, with the same result: the page
    /// hears of the second too, and reads its output.
    #[test]
    fn a_command_as_fast_as_the_last_one_still_looks_different() {
        let phone = DeviceId([0xAD; 32]);
        let finish = || {
            let run =
                Arc::new(Run { control: Control::default(), by: By::Page, started: AtomicBool::new(false) });
            lock(&PHONES).entry(phone).or_default().begin(run.clone());
            ended(phone, &run, Last::Exit(Some(0)));
            view(&phone)
        };
        let (first, second) = (finish(), finish());
        lock(&PHONES).remove(&phone);
        assert_eq!((first.running, &first.last), (second.running, &second.last));
        assert_ne!(first, second);
    }

    /// adb, or a phone, can take many seconds to answer what comes before a command.
    #[test]
    fn stop_ends_a_check_that_still_waits_for_its_answer() {
        let stop_soon = || {
            let control = Arc::new(Control::default());
            let stopping = control.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                stopping.stop();
            });
            control
        };
        assert_eq!(unless_stopped(&stop_soon(), std::future::pending::<()>()), Err(Last::Stopped));
        let (finish, blocked) = std::sync::mpsc::channel::<()>();
        let job = move || {
            let _ = blocked.recv();
        };
        assert_eq!(aside(&stop_soon(), job), Err(Last::Stopped));
        drop(finish);

        // Stopped before it's asked, nothing is; without a stop, the answer comes back.
        let stopped = Control::default();
        stopped.stop();
        assert_eq!(unless_stopped(&stopped, async { panic!("asked") }), Err::<(), _>(Last::Stopped));
        assert_eq!(aside(&Control::default(), || 7), Ok(Some(7)));
    }

    #[test]
    fn a_saved_command_never_shows_in_a_log() {
        let saved = SavedAdbCommand {
            id: "adb-1".into(),
            name: "My secret".into(),
            command: "shell settings put secure token 1234".into(),
        };
        let shown = format!("{saved:?}");
        assert!(shown.contains("adb-1"));
        assert!(!shown.contains("secret") && !shown.contains("1234"), "{shown}");
    }

    #[test]
    fn every_answer_says_something_and_only_a_proved_phone_is_ready() {
        for found in [
            AdbPhone::Off,
            AdbPhone::NoServer,
            AdbPhone::Unauthorized,
            AdbPhone::NoPermissions,
            AdbPhone::NoAnswer,
            AdbPhone::OlderApp,
            AdbPhone::OldAdb,
            AdbPhone::Offline,
            AdbPhone::WirelessRefused,
            AdbPhone::NotThere,
        ] {
            let status = status(Some(&found), "Pixel");
            assert_eq!(status.kind, "todo", "{found:?}");
            assert!(!status.text.is_empty());
        }
        assert_eq!(status(None, "Pixel").kind, "looking");
    }

    #[test]
    fn a_reason_names_the_word_it_is_about() {
        for (line, word) in [("kill-server", "kill-server"), ("-s X shell id", "-s"), ("emu kill", "emu")] {
            let refusal = adb_command::parse(line, cfg!(windows)).unwrap_err();
            assert!(refusal_text(&refusal).contains(word), "{line}");
        }
    }
}
