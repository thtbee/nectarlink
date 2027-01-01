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
//! phone; a saved list is several, one after another, up to the first that fails (#1878).
//! What's typed and what it prints is never logged, and only the saved commands
//! are kept on the disk, and the output only in a file the user chose.
//!
//! A command goes on when the page is left: the sidebar marks it, and a notification says
//! that it ended when NectarLink isn't in front. How far an install or a copy is, is asked
//! of the phone meanwhile, over the same connection.
//!
//! The page also has adb connect to the phone, and pair with it by the code it shows, when
//! the user asks (#1804). Where the phone proved itself over Wi-Fi is tried again after a
//! drop, for as long as the app runs.

use std::{
    collections::HashMap,
    fmt,
    fs::File,
    io::Write,
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime},
};

use nectarlink_core::{
    AdbLook, AdbPairing, AdbPhone, DeviceId, ForwardOwner, LinkState, NodeEvent, ProvedAdb,
};
use nectarlink_desktop_logic::adb_command::{
    self, AdbCommand, BadNames, Control, Ended, Meter, Output, Plan, Progress, Refusal, Update, Watch,
};
use serde::{Deserialize, Serialize};

use crate::{
    core_host,
    i18n::{self, tr},
    phone_install::block_on,
    platform::toast::{self, Toast, ToastEvent},
    settings,
    state::Changes,
};

/// The notifications' group; each phone's latest one is keyed by its ID.
pub const TOAST_GROUP: &str = "nectarlink-adb";

/// The most commands kept.
pub const MAX_SAVED: usize = 50;
/// The most commands a list has.
const MAX_IN_LIST: usize = 50;
/// The longest name one can have, in characters.
const MAX_NAME: usize = 60;
/// Commands the up arrow brings back, for as long as the app runs.
const MAX_HISTORY: usize = 50;
/// How often adb's list is looked at while the page is open.
const LOOK_EVERY: Duration = Duration::from_secs(2);
/// How often a phone that didn't prove itself is asked again while that list stays the same.
const ASK_AGAIN: Duration = Duration::from_secs(30);
/// How long the next command of a list waits for the phone to be back in adb: `root` and
/// others end the connection.
const BACK_LIMIT: Duration = Duration::from_secs(20);
/// How often adb is asked to connect after pairing: the phone announces itself a moment later.
const AFTER_PAIRING: usize = 5;
/// How often a phone is asked how far an install or a copy is. Longer when it answers slowly.
const FOLLOW_EVERY: Duration = Duration::from_secs(1);
/// How long the phone may take to say what's needed to follow a command, which waits for it.
const FOLLOW_LIMIT: Duration = Duration::from_secs(3);
/// The most that's read of an answer about that.
const MAX_ANSWER: usize = 256 * 1024;
/// The most a file gets of a command's output: one left running for days would fill the disk.
const MAX_FILE: u64 = 1024 * 1024 * 1024;
/// The most that waits to be written to it, when the drive is slower than the command.
const MAX_WAITING: u64 = 64 * 1024 * 1024;

/// A command saved on the page, or a list of them, in the settings file.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedAdbCommand {
    /// Never used again once it's removed: a rule names it.
    pub id: String,
    pub name: String,
    /// As typed after `adb`. Empty for a list, so a version from before lists runs nothing
    /// of it rather than a part.
    pub command: String,
    /// A list's commands, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<String>,
    /// The keys that run it from any app, as Settings writes them (`"Ctrl+Alt+1"`). Empty
    /// for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub keys: String,
}

/// A saved command with keys of its own, for the tray to register.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    /// Its ID's number: what the tray says was pressed.
    pub number: u64,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub name: String,
    pub keys: String,
}

/// How a saved command's ID starts; a number follows.
const ID: &str = "adb-";

/// The ID with this `number`, as a saved command has it.
pub fn id_of(number: u64) -> String {
    format!("{ID}{number:016x}")
}

/// The number in a saved command's `id`.
pub fn number_of(id: &str) -> Option<u64> {
    u64::from_str_radix(id.strip_prefix(ID)?, 16).ok()
}

impl SavedAdbCommand {
    fn job(&self) -> Result<Job, String> {
        if self.commands.is_empty() { Job::of(&self.command) } else { Job::list(&self.commands) }
    }
}

impl fmt::Debug for SavedAdbCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SavedAdbCommand").field("id", &self.id).finish_non_exhaustive()
    }
}

/// What's run in one go: a command, or a list of them.
#[derive(Clone, PartialEq, Eq)]
struct Job {
    /// Each as typed, and as adb gets it. Never empty.
    commands: Vec<(String, AdbCommand)>,
    is_list: bool,
}

impl Job {
    fn of(line: &str) -> Result<Self, String> {
        Ok(Job { commands: vec![(line.to_owned(), read(line)?)], is_list: false })
    }

    fn list(lines: &[String]) -> Result<Self, String> {
        let mut commands = Vec::with_capacity(lines.len());
        for line in lines {
            commands.push((line.clone(), read(line)?));
        }
        Ok(Job { commands, is_list: true })
    }
}

fn read(line: &str) -> Result<AdbCommand, String> {
    adb_command::parse(line, cfg!(windows)).map_err(|refusal| refusal_text(&refusal))
}

/// Who started a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    /// Someone on the page, who is told when it ends.
    Page,
    /// A rule in Settings › Shortcuts and rules.
    Rule,
    /// Its own keys, wherever the user is: they're told when it ends.
    Shortcut,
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
    /// It never ran: the phone may not take these file names. The user is asked.
    Names(BadNames),
}

struct Run {
    control: Control,
    by: By,
    /// Which command of adb's it is, such as `install`: all a notification says of it.
    word: String,
    /// How many commands a list has; 0 for one that isn't a list.
    of: usize,
    /// Which of them runs, from 1.
    at: AtomicUsize,
    /// When adb started; until then the phone is asked who it is.
    started: OnceLock<Instant>,
    /// It has printed something.
    printed: AtomicBool,
    progress: Mutex<Option<Shown>>,
}

impl Run {
    fn new(by: By, word: &str) -> Self {
        Run {
            control: Control::default(),
            by,
            word: word.to_owned(),
            of: 0,
            at: AtomicUsize::new(1),
            started: OnceLock::new(),
            printed: AtomicBool::new(false),
            progress: Mutex::new(None),
        }
    }

    /// Which command of a list runs, and of how many.
    fn step(&self) -> Option<(usize, usize)> {
        (self.of > 0).then(|| (self.at.load(Ordering::Acquire), self.of))
    }
}

/// How far an install or a copy is, and how many bytes come in a second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    pub progress: Progress,
    pub speed: Option<u64>,
}

/// A file that gets all a command prints. A thread of its own writes it, until this is
/// dropped: a slow drive holds up neither the command nor the window.
struct Saving {
    path: PathBuf,
    /// How much more it may get.
    left: u64,
    texts: mpsc::Sender<String>,
    state: Arc<SavingState>,
}

#[derive(Default)]
struct SavingState {
    /// Bytes that aren't written yet.
    waiting: AtomicU64,
    /// Some of the output isn't in the file.
    incomplete: AtomicBool,
}

impl Saving {
    /// Whether `text` is on its way to the file. If not, it's given up on.
    fn add(&mut self, text: String) -> bool {
        let size = text.len() as u64;
        let fits = size <= self.left
            && self.state.waiting.fetch_add(size, Ordering::Relaxed) + size <= MAX_WAITING
            && self.texts.send(text).is_ok();
        self.left = self.left.saturating_sub(size);
        if !fits {
            self.state.incomplete.store(true, Ordering::Release);
        }
        fits
    }
}

/// Writes `texts` to a new file at `path` until no more come. Whether all of it is there.
fn write_file(path: &Path, texts: mpsc::Receiver<String>, state: &SavingState) -> bool {
    let written = File::create(path).and_then(|mut file| {
        for text in texts {
            file.write_all(text.as_bytes())?;
            state.waiting.fetch_sub(text.len() as u64, Ordering::Relaxed);
        }
        Ok(())
    });
    if let Err(e) = &written {
        tracing::warn!(kind = ?e.kind(), "couldn't save an adb command's output");
    }
    written.is_ok() && !state.incomplete.load(Ordering::Acquire)
}

/// Adds `text` to the file, if there's one that still takes it.
fn add_to(slot: &Mutex<Option<Saving>>, text: String) -> bool {
    let mut slot = lock(slot);
    let added = slot.as_mut().is_some_and(|saving| saving.add(text));
    if !added {
        *slot = None;
    }
    added
}

#[derive(Default)]
struct Phone {
    run: Option<Arc<Run>>,
    /// Which command the output and `last` are of, counted over all phones; 0 for none.
    number: u64,
    last: Last,
    /// Where in its list the last command was.
    step: Option<(usize, usize)>,
    /// What [`Last::Names`] is about, to run it anyway.
    held: Option<Job>,
    /// How long the last command ran.
    took: Duration,
    output: Arc<Mutex<Output>>,
    /// Always locked after `output`, so the file gets it in order.
    saving: Arc<Mutex<Option<Saving>>>,
    /// The connection it proved itself over, and what adb last knew of it.
    proved: Option<ProvedAdb>,
    found: Option<AdbPhone>,
    /// Where it proved itself over Wi-Fi: adb connects there again after a drop.
    address: Option<SocketAddr>,
    /// adb reaches it the other way too: by Wi-Fi beside a cable, or by a cable.
    other_way: bool,
    /// Which of the two the user picked: Wi-Fi, or the cable.
    wireless: Option<bool>,
    /// It was there over Wi-Fi a moment ago, and is looked for again.
    again: bool,
    /// adb connects to it because the user asked, or pairs with it.
    connecting: bool,
    /// Why that didn't work.
    connect_problem: String,
}

impl Phone {
    /// `run` starts: what the one before it printed goes. Where its own output goes.
    fn begin(&mut self, run: Arc<Run>) -> Arc<Mutex<Output>> {
        static RUNS: AtomicU64 = AtomicU64::new(0);
        self.run = Some(run);
        self.number = RUNS.fetch_add(1, Ordering::Relaxed) + 1;
        self.last = Last::Nothing;
        self.step = None;
        self.held = None;
        self.took = Duration::ZERO;
        lock(&self.output).clear();
        self.output.clone()
    }
}

impl Phone {
    /// adb has this of the phone now. Whether that's new.
    fn found_as(&mut self, found: &AdbPhone) -> bool {
        let was_again = std::mem::take(&mut self.again);
        if self.found.as_ref() == Some(found) {
            return was_again;
        }
        self.proved = if let AdbPhone::Ready(proved) = found { Some(proved.clone()) } else { None };
        // Wireless debugging found by its name is found by it again; only an address has to
        // be kept.
        if let Some(proved) = self.proved.as_ref().filter(|proved| proved.wireless)
            && let Ok(address) = proved.serial.parse()
        {
            self.address = Some(address);
        }
        if self.proved.is_some() {
            self.connect_problem.clear();
        } else {
            self.other_way = false;
        }
        self.found = Some(found.clone());
        true
    }

    /// Whether the connection the phone was found over isn't in adb's list any more, and was
    /// one that can come back by itself.
    fn dropped(&self, listed: &[nectarlink_adb::AdbDevice]) -> bool {
        self.proved.as_ref().is_some_and(|proved| {
            let there = |device: &nectarlink_adb::AdbDevice| {
                device.is_online() && device.transport() == Some(proved.transport)
            };
            proved.wireless && !listed.iter().any(there)
        })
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
    /// Which command of a list runs, or was the last to, and of how many.
    pub step: Option<(usize, usize)>,
    /// The output's beginning is gone.
    pub cut: bool,
    /// It has printed something.
    pub printed: bool,
    pub progress: Option<Shown>,
    /// The file that gets all it prints.
    pub saving: Option<PathBuf>,
}

static PHONES: LazyLock<Mutex<HashMap<DeviceId, Phone>>> = LazyLock::new(Mutex::default);
static HISTORY: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// The phone the open page is for, and a number for each time that changed.
static WATCHED: Mutex<(u64, Option<DeviceId>)> = Mutex::new((0, None));
/// The app's window is the one in front.
static IN_FRONT: AtomicBool = AtomicBool::new(false);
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
            let_go(&phone);
        }
        lock(&HISTORY).clear();
    }
    register_shortcuts();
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
    read(line)?;
    keep(settings::adb_saved_commands(), "", name, vec![line.to_owned()]).map(keep_saved)
}

/// Saves `text`, a command on each line, as `name`: in the place of the saved command `id`,
/// or as a new one for "". The reason it can't be saved, if any.
pub fn save_list(id: &str, name: &str, text: &str) -> Result<(), String> {
    let commands = adb_command::parse_list(text, cfg!(windows)).map_err(|(line, refusal)| {
        let why = refusal_text(&refusal);
        if refusal == Refusal::Empty { why } else { tr!("AdbCommands", "Line %1: %2", line, why) }
    })?;
    if commands.len() > MAX_IN_LIST {
        return Err(tr!("AdbCommands", "A list can have up to %1 commands.", MAX_IN_LIST));
    }
    keep(settings::adb_saved_commands(), id, name, commands).map(keep_saved)
}

/// `saved` with `commands`, which can run, as [`save_list`] puts them there.
fn keep(
    mut saved: Vec<SavedAdbCommand>,
    id: &str,
    name: &str,
    mut commands: Vec<String>,
) -> Result<Vec<SavedAdbCommand>, String> {
    let name = match name.trim() {
        "" => commands.first().map_or("", String::as_str),
        name => name,
    };
    let name = name.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
    let command = if commands.len() == 1 { commands.remove(0) } else { String::new() };
    if let Some(old) = saved.iter_mut().find(|old| old.id == id) {
        // Its ID stays: a rule may name it. So do its keys.
        let keys = std::mem::take(&mut old.keys);
        *old = SavedAdbCommand { id: id.to_owned(), name, command, commands, keys };
        return Ok(saved);
    }
    if saved.len() >= MAX_SAVED {
        return Err(tr!("AdbCommands", "%1 commands are saved already. Remove one first.", MAX_SAVED));
    }
    saved.push(SavedAdbCommand { id: id_of(rand::random()), name, command, commands, keys: String::new() });
    Ok(saved)
}

pub fn remove(id: &str) {
    let mut saved = settings::adb_saved_commands();
    saved.retain(|command| command.id != id);
    keep_saved(saved);
}

fn keep_saved(saved: Vec<SavedAdbCommand>) {
    settings::set_adb_saved_commands(saved.clone());
    save_settings(move |s| s.adb_saved_commands = saved);
    register_shortcuts();
    changed();
}

// ---- Their own keys (#1878) ----

/// Gives the saved command `id` these keys, or none for "".
pub fn set_keys(id: &str, keys: &str) {
    let mut saved = settings::adb_saved_commands();
    let Some(command) = saved.iter_mut().find(|command| command.id == id) else { return };
    keys.trim().clone_into(&mut command.keys);
    keep_saved(saved);
}

/// The saved commands with keys, none while adb commands are off.
fn shortcuts(enabled: bool, saved: &[SavedAdbCommand]) -> Vec<Shortcut> {
    let of = |command: &SavedAdbCommand| {
        let number = number_of(&command.id).filter(|_| enabled && !command.keys.is_empty())?;
        Some(Shortcut { number, name: command.name.clone(), keys: command.keys.clone() })
    };
    saved.iter().filter_map(of).collect()
}

/// Has the tray listen for their keys as they are now.
pub fn register_shortcuts() {
    crate::platform::tray::set_adb_hotkeys(shortcuts(enabled(), &settings::adb_saved_commands()));
}

/// The keys of the saved command with this `number` were pressed: it runs on the phone the
/// app shows, or says why it can't.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn run_by_shortcut(number: u64) {
    let saved = settings::adb_saved_commands();
    // Taken away, or turned off, since the keys were registered.
    if !shortcuts(enabled(), &saved).iter().any(|shortcut| shortcut.number == number) {
        return;
    }
    let Some(saved) = saved.into_iter().find(|command| number_of(&command.id) == Some(number)) else {
        return;
    };
    let job = saved.job();
    let word = job.as_ref().ok().and_then(|job| job.commands[0].1.args.first().cloned()).unwrap_or_default();
    let phone = crate::beside_shortcuts::phone_shown();
    let started = match phone {
        Some(phone) => job.and_then(|job| start(phone, job, By::Shortcut, false, None)),
        None => Err(crate::bridge::app::describe(&nectarlink_core::Error::Offline)),
    };
    if let Err(why) = started {
        let key = phone.map(|phone| phone.to_string()).unwrap_or_default();
        toast::show(notification(key, tr!("AdbCommands", "adb %1 didn't run", word), why));
    }
}

// ---- Running ----

/// Runs `line` on `phone`, from the page. What's wrong with it, if anything.
pub fn run(phone: DeviceId, line: &str) -> Result<(), String> {
    let line = line.trim_start();
    start(phone, Job::of(line)?, By::Page, false, None)?;
    let mut history = lock(&HISTORY);
    history.retain(|old| old != line);
    history.push(line.to_owned());
    let over = history.len().saturating_sub(MAX_HISTORY);
    history.drain(..over);
    Ok(())
}

/// Runs the saved command or list `id` on `phone`, from the page. Why it can't, if so.
pub fn run_from_page(phone: DeviceId, id: &str) -> Result<(), String> {
    match settings::adb_saved_commands().into_iter().find(|command| command.id == id) {
        Some(saved) => start(phone, saved.job()?, By::Page, false, None),
        None => Ok(()),
    }
}

/// Runs what waits for an answer about its file names ([`Last::Names`]).
pub fn run_anyway(phone: DeviceId) -> Result<(), String> {
    let held = lock(&PHONES).get_mut(&phone).and_then(|entry| entry.held.take());
    held.map_or(Ok(()), |job| start(phone, job, By::Page, true, None))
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
    // There's nobody to ask about file names: adb says what it couldn't copy.
    let started = saved.job().and_then(|job| start(*phone, job, By::Rule, true, Some(on_start)));
    started.map_err(|_| "the saved adb command can't run now".into())
}

/// The commands typed since the app started, the oldest first.
pub fn history() -> Vec<String> {
    lock(&HISTORY).clone()
}

/// `any_names`: file names the phone may not take don't hold it up.
fn start(
    phone: DeviceId,
    job: Job,
    by: By,
    any_names: bool,
    on_start: Option<OnStart>,
) -> Result<(), String> {
    let word = job.commands.first().and_then(|(_, command)| command.args.first());
    let mut run = Run::new(by, word.map_or("", String::as_str));
    run.of = if job.is_list { job.commands.len() } else { 0 };
    let run = Arc::new(run);
    let (output, saving) = {
        let mut phones = lock(&PHONES);
        // Under the lock: turning it off, or quitting, stops what's in the list after this.
        if !enabled() || ENDING.load(Ordering::Acquire) {
            return Err(tr!("AdbCommands", "adb commands are off in Settings."));
        }
        let entry = phones.entry(phone).or_default();
        if entry.run.is_some() {
            return Err(tr!("AdbCommands", "A command is already running on this phone. Stop it first."));
        }
        (entry.begin(run.clone()), entry.saving.clone())
    };
    changed();
    let working = run.clone();
    // It lives as long as the command: on Linux adb ends with it.
    let thread = nectarlink_core::threads::spawn("adb-command", move || {
        let last = work(phone, &job, &working, &output, &saving, any_names, on_start);
        lock(&output).end();
        let held = matches!(last, Last::Names(_)).then_some(job);
        ended(phone, &working, last, held);
    });
    if thread.is_none() {
        let why = tr!("AdbCommands", "This PC couldn't start the command.");
        ended(phone, &run, Last::Failed(why), None);
    }
    Ok(())
}

/// `held`: what [`Last::Names`] is about.
fn ended(phone: DeviceId, run: &Arc<Run>, last: Last, held: Option<Job>) {
    // How, but never what.
    match &last {
        Last::Exit(code) => tracing::info!(peer = %phone.short(), ?code, "an adb command ended"),
        Last::Stopped => tracing::info!(peer = %phone.short(), "an adb command was stopped"),
        Last::Failed(_) | Last::Names(_) => {
            tracing::info!(peer = %phone.short(), "an adb command didn't run")
        }
        Last::Nothing => {}
    }
    let took = run.started.get().map(Instant::elapsed).unwrap_or_default();
    let mut current = false;
    if let Some(entry) = lock(&PHONES).get_mut(&phone)
        && entry.run.as_ref().is_some_and(|now| Arc::ptr_eq(now, run))
    {
        entry.run = None;
        entry.last = last.clone();
        entry.step = run.step();
        entry.held = held;
        entry.took = took;
        current = true;
    }
    changed();
    if current {
        stop_saving(&phone);
        let in_front = IN_FRONT.load(Ordering::Acquire);
        let seen = match run.by {
            By::Page => in_front,
            By::Rule => true,
            By::Shortcut => in_front && lock(&WATCHED).1 == Some(phone),
        };
        if !seen && !ENDING.load(Ordering::Acquire) {
            tell(phone, run, &last, took);
        }
    }
}

/// Says that a command ended, to someone who is in another window. Not what was typed: a
/// notification stays where others can see it.
fn tell(phone: DeviceId, run: &Run, last: &Last, took: Duration) {
    if crate::notifications::quiet_now() {
        return;
    }
    let Some((title, body)) = notice(&run.word, run.step(), last, took, &name_of(phone)) else { return };
    toast::show(notification(phone.to_string(), title, body));
}

fn notification(key: String, title: String, body: String) -> Toast {
    Toast {
        device: TOAST_GROUP.into(),
        key,
        title,
        body,
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: Vec::new(),
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    }
}

/// The notification's title and text; none for a command the user stopped. `step`: how far a
/// list came.
fn notice(
    word: &str,
    step: Option<(usize, usize)>,
    last: &Last,
    took: Duration,
    name: &str,
) -> Option<(String, String)> {
    let stopped_at = step
        .map(|(at, of)| tr!("AdbCommands", "Your list of adb commands stopped at command %1 of %2", at, of));
    let title = match last {
        Last::Exit(Some(0)) if step.is_some() => tr!("AdbCommands", "Your list of adb commands is done"),
        Last::Exit(_) if stopped_at.is_some() => stopped_at.unwrap_or_default(),
        Last::Exit(Some(0)) => tr!("AdbCommands", "adb %1 is done", word),
        Last::Exit(Some(code)) => tr!("AdbCommands", "adb %1 ended with exit code %2", word, code),
        Last::Exit(None) => tr!("AdbCommands", "adb %1 ended without an exit code", word),
        Last::Failed(why) => {
            let title = stopped_at.unwrap_or_else(|| tr!("AdbCommands", "adb %1 didn't run", word));
            return Some((title, why.clone()));
        }
        Last::Names(_) => {
            let why = tr!("AdbCommands", "The phone may not take some of the file names.");
            return Some((tr!("AdbCommands", "adb %1 didn't run", "push"), why));
        }
        Last::Stopped | Last::Nothing => return None,
    };
    let seconds = took.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    let took = if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    };
    Some((title, format!("{} · {}", i18n::name(name), i18n::digits(&took))))
}

/// What the user did with that notification: clicked, it opens the page for the phone.
pub fn on_toast(event: &ToastEvent) {
    if let ToastEvent::Opened { key, .. } = event {
        match key.parse::<DeviceId>() {
            Ok(phone) if enabled() => crate::bridge::app::show_adb(phone),
            _ => crate::bridge::app::request_activation(),
        }
    }
}

/// Whether the app's window is the one in front.
pub fn set_in_front(on: bool) {
    IN_FRONT.store(on, Ordering::Release);
    forget_notice();
}

/// Someone is looking at the page: its phone's notification has done its job.
fn forget_notice() {
    if IN_FRONT.load(Ordering::Acquire)
        && let Some(phone) = lock(&WATCHED).1
    {
        toast::remove(TOAST_GROUP, &phone.to_string());
    }
}

/// Runs all of `job` on the phone, up to the first command that fails.
fn work(
    phone: DeviceId,
    job: &Job,
    run: &Arc<Run>,
    output: &Arc<Mutex<Output>>,
    saving: &Arc<Mutex<Option<Saving>>>,
    any_names: bool,
    mut on_start: Option<OnStart>,
) -> Last {
    if !any_names {
        // Before the first command, for all of them: a list shouldn't stop half-way to ask.
        let commands: Vec<AdbCommand> = job.commands.iter().map(|(_, command)| command.clone()).collect();
        match aside(&run.control, move || names_in(&commands, &folder())) {
            Ok(Some(bad)) if !bad.is_empty() => return Last::Names(bad),
            Ok(_) => {}
            Err(last) => return last,
        }
    }
    in_order(job, run, |line, command| {
        if job.is_list {
            print_line(output, saving, &format!("$ adb {line}"));
            changed();
        }
        work_one(phone, command, run, output, saving, &mut on_start)
    })
}

/// Hands each command of `job` to `one`, as long as the one before it ended well. How the
/// last of them ended.
fn in_order(job: &Job, run: &Run, mut one: impl FnMut(&str, &AdbCommand) -> Last) -> Last {
    let mut last = Last::Nothing;
    for (at, (line, command)) in job.commands.iter().enumerate() {
        run.at.store(at + 1, Ordering::Release);
        last = one(line, command);
        if last != Last::Exit(Some(0)) {
            break;
        }
    }
    last
}

/// The file names in `commands` the phone may not take.
fn names_in(commands: &[AdbCommand], dir: &Path) -> BadNames {
    let mut bad = BadNames::default();
    for command in commands {
        bad.add(adb_command::bad_names(command, dir));
    }
    bad
}

/// Finds the phone, has it prove itself, and runs `command` on it to its end.
fn work_one(
    phone: DeviceId,
    command: &AdbCommand,
    run: &Arc<Run>,
    output: &Arc<Mutex<Output>>,
    saving: &Arc<Mutex<Option<Saving>>>,
    on_start: &mut Option<OnStart>,
) -> Last {
    let next = run.started.get().is_some();
    let (adb, proved) = match ready(phone, command, &run.control, next) {
        Ok(ready) => ready,
        Err(last) => return last,
    };
    let watch = match prepare(command, &proved, &run.control) {
        Ok(watch) => watch,
        Err(last) => return last,
    };
    tracing::info!(peer = %phone.short(), by = ?run.by, wireless = proved.wireless, "running an adb command");
    let _ = run.started.set(Instant::now());
    changed();
    if let Some(started) = on_start.take() {
        started();
    }
    let args = adb_command::full_args(proved.server, proved.transport, command);
    let over = Arc::new(AtomicBool::new(false));
    if let Some(watch) = watch {
        core_host::spawn(follow(run.clone(), over.clone(), proved, watch));
    }
    let (into, file, printing) = (output.clone(), saving.clone(), run.clone());
    // The page reads it on its own time, so a flood of output asks nothing of the window.
    let on_output = move |bytes: &[u8]| {
        take_output(&into, &file, bytes);
        if !printing.printed.swap(true, Ordering::AcqRel) {
            changed();
        }
    };
    let ended = adb_command::run(&adb, &args, &folder(), &run.control, on_output);
    {
        // Under the lock, so nothing about this one shows with the next.
        let mut progress = lock(&run.progress);
        over.store(true, Ordering::Release);
        *progress = None;
    }
    match ended {
        Ok(Ended::Exit(code)) => Last::Exit(code),
        Ok(Ended::Stopped) => Last::Stopped,
        Err(e) => {
            tracing::warn!(kind = ?e.kind(), "couldn't run adb");
            Last::Failed(tr!("AdbCommands", "This PC couldn't run adb."))
        }
    }
}

/// Keeps what the command printed, for the page and for the file that gets all of it.
fn take_output(output: &Mutex<Output>, saving: &Mutex<Option<Saving>>, bytes: &[u8]) {
    write_output(output, saving, |output| output.push(bytes));
}

/// Puts `line` in the output, on a line of its own: what comes after it is another command's.
fn print_line(output: &Mutex<Output>, saving: &Mutex<Option<Saving>>, line: &str) {
    write_output(output, saving, |output| {
        output.start_line();
        output.push(line.as_bytes());
        output.push(b"\n");
    });
}

fn write_output(output: &Mutex<Output>, saving: &Mutex<Option<Saving>>, write: impl FnOnce(&mut Output)) {
    let mut output = lock(output);
    write(&mut output);
    if let Some(text) = output.take_record()
        && !add_to(saving, text)
    {
        output.stop_record();
    }
}

/// What's needed to follow how far `command` is, if it's an install or a copy. It runs
/// without that when the phone doesn't say it in time; a stop ends it here too.
fn prepare(command: &AdbCommand, phone: &ProvedAdb, control: &Control) -> Result<Option<Watch>, Last> {
    let (command, dir) = (command.clone(), folder());
    // Its files can be many, or on a slow drive.
    let Some(plan) = aside(control, move || Plan::of(&command, &dir))?.flatten() else { return Ok(None) };
    let Some(ask) = plan.opening() else { return Ok(plan.open("")) };
    let asking = nectarlink_adb::shell_output_over(phone.server, phone.transport, &ask, MAX_ANSWER);
    // Made inside, where the clock it needs runs.
    let answer = unless_stopped(control, async { tokio::time::timeout(FOLLOW_LIMIT, asking).await })?;
    Ok(answer.ok().and_then(Result::ok).and_then(|answer| plan.open(&answer)))
}

/// Keeps `run`'s progress up to date until the command is `over`.
async fn follow(run: Arc<Run>, over: Arc<AtomicBool>, phone: ProvedAdb, mut watch: Watch) {
    let mut meter = Meter::default();
    let began = Instant::now();
    while !over.load(Ordering::Acquire) {
        let asked = Instant::now();
        let answer = match watch.ask() {
            Some(ask) => nectarlink_adb::shell_output_over(phone.server, phone.transport, ask, MAX_ANSWER)
                .await
                .unwrap_or_default(),
            None => String::new(),
        };
        // It may look at files on this PC.
        let read = tokio::task::spawn_blocking(move || {
            let progress = watch.read(&answer);
            (watch, progress)
        });
        let Ok((same, progress)) = read.await else { return };
        watch = same;
        if let Some(progress) = progress {
            let shown = Shown { progress, speed: meter.add(began.elapsed(), progress.done) };
            let is_new = {
                let mut now = lock(&run.progress);
                if over.load(Ordering::Acquire) {
                    return;
                }
                now.replace(shown) != Some(shown)
            };
            if is_new {
                changed();
            }
        }
        tokio::time::sleep(FOLLOW_EVERY.max(asked.elapsed() * 4)).await;
    }
}

/// All that comes before `command` runs: the adb to run it with, and the phone that proved
/// itself. Else how it ended without running; a stop ends it at any point. `next`: another
/// command came before it, which can have ended the phone's connection.
fn ready(
    phone: DeviceId,
    command: &AdbCommand,
    control: &Control,
    next: bool,
) -> Result<(PathBuf, ProvedAdb), Last> {
    let why = |found: &AdbPhone| Last::Failed(status(Some(found), &name_of(phone), is_linked(phone)).text);
    let or_why = |found: AdbPhone| match found {
        AdbPhone::Ready(proved) => Ok(proved),
        found => Err(why(&found)),
    };
    let began = Instant::now();
    let mut found = find(phone, control)?;
    while next && comes_back(&found) && began.elapsed() < BACK_LIMIT {
        unless_stopped(control, async { tokio::time::sleep(Duration::from_millis(500)).await })?;
        found = find(phone, control)?;
    }
    let proved = or_why(found)?;
    let Some(adb) = nectarlink_core::locate_adb() else {
        return Err(why(&AdbPhone::NoServer));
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

/// Whether a phone that was there a moment ago may only be on its way back.
fn comes_back(found: &AdbPhone) -> bool {
    matches!(found, AdbPhone::NotThere | AdbPhone::Offline | AdbPhone::NoAnswer)
}

/// How `phone` is looked for in adb: where it was before too, and the way the user picked.
fn look_for(phone: &DeviceId) -> AdbLook {
    let phones = lock(&PHONES);
    let entry = phones.get(phone);
    AdbLook {
        proved: None,
        may_connect: true,
        addrs: entry.and_then(|entry| entry.address).into_iter().collect(),
        usual_port: false,
        wireless: entry.and_then(|entry| entry.wireless),
    }
}

/// What adb has of `phone` now, asked anew.
fn find(phone: DeviceId, control: &Control) -> Result<AdbPhone, Last> {
    if !core_host::adb_enabled() {
        return Ok(AdbPhone::Off);
    }
    let Some(node) = core_host::node() else { return Ok(AdbPhone::NoServer) };
    let mut found = unless_stopped(control, node.adb_phone_by(phone, look_for(&phone)))?;
    if found == AdbPhone::NoServer && nectarlink_core::locate_adb().is_some() {
        aside(control, || nectarlink_core::start_adb_server(nectarlink_core::configured_adb_server()))?;
        found = unless_stopped(control, node.adb_phone_by(phone, look_for(&phone)))?;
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
        "Another version of adb is running. Close the app that uses it, then try again."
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
            tr!("AdbCommands", "NectarLink uses that port. Choose another.")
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

/// `phone` isn't one of [`PHONES`] any more: nothing finds what it runs and saves after this.
fn let_go(phone: &Phone) {
    stop_run(phone);
    end_file(&phone.output, &phone.saving);
}

/// Stops what runs on `phone`, whoever started it.
pub fn stop(phone: &DeviceId) {
    if let Some(phone) = lock(&PHONES).get(phone) {
        stop_run(phone);
    }
}

/// The page closed: phones aren't looked for any more. What runs goes on.
pub fn leave() {
    watch(None);
}

/// The phones a command runs on.
pub fn running_on() -> Vec<DeviceId> {
    lock(&PHONES).iter().filter(|(_, phone)| phone.run.is_some()).map(|(id, _)| *id).collect()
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
        let_go(&phone);
    }
}

// ---- What the page shows ----

pub fn view(phone: &DeviceId) -> View {
    lock(&PHONES).get(phone).map_or_else(View::default, |phone| View {
        number: phone.number,
        running: phone.run.is_some(),
        started: phone.run.as_ref().is_some_and(|run| run.started.get().is_some()),
        last: phone.last.clone(),
        step: phone.run.as_ref().map_or(phone.step, |run| run.step()),
        cut: lock(&phone.output).is_cut(),
        printed: phone.run.as_ref().is_some_and(|run| run.printed.load(Ordering::Acquire)),
        progress: phone.run.as_ref().and_then(|run| *lock(&run.progress)),
        saving: lock(&phone.saving).as_ref().map(|saving| saving.path.clone()),
    })
}

/// How long the command on `phone` has been running, or ran.
pub fn time(phone: &DeviceId) -> Duration {
    lock(&PHONES).get(phone).map_or(Duration::ZERO, |phone| match &phone.run {
        Some(run) => run.started.get().map(Instant::elapsed).unwrap_or_default(),
        None => phone.took,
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

/// Shows only the lines with `text` in them; all of them when it's empty. The page starts
/// over with [`whole_output`].
pub fn set_filter(phone: &DeviceId, text: &str) {
    output(phone, |output| output.set_filter(text));
}

/// Saves all that's kept of the output to `path`, whatever the filter, and what the command
/// that runs still prints. Says where it is, or that it couldn't, at the end.
pub fn save_output(phone: DeviceId, path: PathBuf) {
    let parts = lock(&PHONES).get(&phone).map(|entry| (entry.output.clone(), entry.saving.clone()));
    let Some((output, slot)) = parts else { return };
    let (texts, to_write) = mpsc::channel();
    let state = Arc::new(SavingState::default());
    let mut saving = Saving { path: path.clone(), left: MAX_FILE, texts, state: state.clone() };
    {
        // Under the output's lock, so nothing printed now is missed or comes twice.
        let mut output = lock(&output);
        saving.add(output.start_record().to_owned());
        *lock(&slot) = Some(saving);
    }
    let saving = slot.clone();
    let writer = nectarlink_core::threads::spawn("adb-save", move || {
        let whole = write_file(&path, to_write, &state);
        // It's still there after an error.
        lock(&saving).take_if(|saving| Arc::ptr_eq(&saving.state, &state));
        changed();
        crate::bridge::app::show_message(if whole {
            tr!("TextsBackup", "Saved to %1", i18n::name(&path.display().to_string()))
        } else {
            tr!("AdbCommands", "Not all of the output could be saved.")
        });
    });
    // A command that has ended prints nothing more, and the phone may be gone by now.
    if writer.is_none() || !running_on().contains(&phone) {
        end_file(&output, &slot);
    }
    if writer.is_none() {
        crate::bridge::app::show_message(tr!("AdbCommands", "Not all of the output could be saved."));
    }
    changed();
}

/// Ends the file that gets the output, if there's one.
pub fn stop_saving(phone: &DeviceId) {
    let parts = lock(&PHONES).get(phone).map(|entry| (entry.output.clone(), entry.saving.clone()));
    if let Some((output, slot)) = parts
        && end_file(&output, &slot)
    {
        changed();
    }
}

/// Ends the file that gets `output`. Whether there was one.
fn end_file(output: &Mutex<Output>, slot: &Mutex<Option<Saving>>) -> bool {
    lock(output).stop_record();
    lock(slot).take().is_some()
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
        phone.step = None;
        phone.held = None;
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
    /// "connection" (Settings › Connection), "connect" (have adb connect to it), or nothing.
    pub action: &'static str,
}

/// How the phone and adb are connected, for the page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reach {
    /// NectarLink itself is connected to it.
    pub linked: bool,
    /// adb reaches it over Wi-Fi, and not by a cable.
    pub wireless: bool,
    /// adb reaches it both ways, so the user can pick.
    pub both: bool,
    pub connecting: bool,
    pub problem: String,
}

pub fn reach(phone: &DeviceId) -> Reach {
    let linked = is_linked(*phone);
    lock(&PHONES).get(phone).map_or_else(
        || Reach { linked, ..Default::default() },
        |entry| Reach {
            linked,
            wireless: entry.proved.as_ref().is_some_and(|proved| proved.wireless),
            both: entry.proved.is_some() && entry.other_way,
            connecting: entry.connecting,
            problem: entry.connect_problem.clone(),
        },
    )
}

fn is_linked(phone: DeviceId) -> bool {
    core_host::try_host().is_some_and(|host| {
        host.hub.read(|s| s.device(&phone).is_some_and(|d| matches!(d.link, LinkState::Online { .. })))
    })
}

/// What the page says about `phone` now.
pub fn status_of(phone: DeviceId) -> Status {
    let (found, again) = if core_host::adb_enabled() {
        let phones = lock(&PHONES);
        let entry = phones.get(&phone);
        (entry.and_then(|entry| entry.found.clone()), entry.is_some_and(|entry| entry.again))
    } else {
        (Some(AdbPhone::Off), false)
    };
    let name = name_of(phone);
    if again {
        let text = tr!("AdbCommands", "The connection dropped. Connecting adb to %1 again…", name);
        return Status { kind: "looking", text, action: "" };
    }
    status(found.as_ref(), &name, is_linked(phone))
}

fn name_of(phone: DeviceId) -> String {
    core_host::try_host().and_then(|host| host.hub.read(|s| s.name_of(&phone))).unwrap_or_default()
}

/// `linked`: NectarLink itself is connected to the phone, so its app runs.
fn status(found: Option<&AdbPhone>, name: &str, linked: bool) -> Status {
    let todo = |text: String| Status { kind: "todo", text, action: "" };
    let connect = |text: String| Status { action: "connect", ..todo(text) };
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
            ..todo(tr!("AdbCommands", "Turn on Use USB debugging in Settings, then restart NectarLink."))
        },
        Some(AdbPhone::NoServer) if nectarlink_core::locate_adb().is_none() => Status {
            action: "install",
            ..todo(tr!("AdbCommands", "This PC has no adb yet. Get it in Settings › Install on a phone."))
        },
        Some(AdbPhone::NoServer) => {
            todo(tr!("AdbCommands", "adb isn't answering. NectarLink is starting it."))
        }
        Some(AdbPhone::Unauthorized) => {
            todo(tr!("AdbCommands", "Unlock %1 and allow USB debugging when it asks.", name))
        }
        Some(AdbPhone::NoPermissions) => todo(tr!(
            "AdbCommands",
            "Install your distribution's Android udev rules, then plug the phone in again."
        )),
        // What didn't answer is another device in adb, then, or the phone is locked.
        Some(AdbPhone::NoAnswer) if linked => {
            connect(tr!("AdbCommands", "adb doesn't reach %1. Unlock it, then connect it.", name))
        }
        Some(AdbPhone::NoAnswer) => connect(tr!("AdbCommands", "Unlock %1 and open NectarLink on it.", name)),
        Some(AdbPhone::OlderApp) => {
            todo(tr!("AdbCommands", "Update NectarLink on %1 to use this page.", name))
        }
        Some(AdbPhone::OldAdb) => todo(tr!(
            "AdbCommands",
            "The adb on this PC is too old. Update Android's platform-tools, then restart this PC."
        )),
        Some(AdbPhone::Offline) => connect(tr!(
            "AdbCommands",
            "The phone doesn't answer adb. Plug it in again, or turn Wireless debugging off and on."
        )),
        Some(AdbPhone::WirelessRefused) => connect(tr!(
            "AdbCommands",
            "adb on this PC isn't paired with %1. Pair them here, or use a cable.",
            name
        )),
        Some(AdbPhone::NotThere) => connect(tr!(
            "AdbCommands",
            "In %1's Developer options, turn on USB debugging and plug it in, or turn on Wireless debugging.",
            name
        )),
    }
}

/// Why a command isn't run, for the page.
fn refusal_text(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Empty => tr!("AdbCommands", "Type a command, such as shell getprop."),
        Refusal::TooLong => tr!("AdbCommands", "That command is too long."),
        Refusal::OpenQuote => tr!("AdbCommands", "A quote isn't closed."),
        Refusal::BadCharacter => tr!("AdbCommands", "It has a character that can't be sent."),
        Refusal::Option(option) => tr!("AdbCommands", "Leave out %1. NectarLink picks the phone.", option),
        Refusal::Server(word) => {
            tr!("AdbCommands", "%1 can't run here. Other apps use this adb too.", word)
        }
        Refusal::Connection(word) => {
            tr!("AdbCommands", "%1 can't run here. It changes adb's connections.", word)
        }
        Refusal::Keys(word) => tr!("AdbCommands", "%1 can't run here. It changes adb's own keys.", word),
        Refusal::OpenShell => {
            tr!("AdbCommands", "Add a command after shell. This page isn't a terminal.")
        }
        Refusal::AllForwards => {
            tr!("AdbCommands", "This would remove NectarLink's cable connection too. Remove one by its port.")
        }
        Refusal::TunnelPort => {
            tr!("AdbCommands", "NectarLink uses that port. Choose another.")
        }
        Refusal::Incremental => {
            tr!("AdbCommands", "--incremental can't be used here. Leave it out.")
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
        if !phones.entry(phone).or_default().found_as(found) {
            return;
        }
    }
    changed();
}

/// Changes what's kept of `phone`, while adb commands are on and it's paired.
fn change(phone: DeviceId, change: impl FnOnce(&mut Phone)) {
    if let Some(entry) = lock(&PHONES).get_mut(&phone) {
        change(entry);
    }
    changed();
}

/// Reads an address the user typed: `192.168.1.20:5555`, or without the port adb's usual one.
/// `None` for nothing.
fn read_address(text: &str) -> Result<Option<SocketAddr>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let whole =
        text.parse::<SocketAddr>().or_else(|_| text.parse::<IpAddr>().map(|ip| SocketAddr::new(ip, 5555)));
    whole.map(Some).map_err(|_| tr!("AdbCommands", "Type the address as %1.", "192.168.1.20:5555"))
}

/// Begins to connect or pair, unless that's under way. Whether it does.
fn begin_connecting(phone: DeviceId) -> bool {
    let mut begins = false;
    {
        let mut phones = lock(&PHONES);
        if enabled() && !ENDING.load(Ordering::Acquire) {
            let entry = phones.entry(phone).or_default();
            begins = !std::mem::replace(&mut entry.connecting, true);
            if begins {
                entry.connect_problem.clear();
            }
        }
    }
    changed();
    begins
}

/// Has adb connect to `phone`: at `address`, or without one where it was before, where adb
/// finds it, and at the port adb usually listens on. What's wrong with the address, if so.
pub fn connect(phone: DeviceId, address: &str) -> Result<(), String> {
    let address = read_address(address)?;
    if begin_connecting(phone) {
        core_host::spawn(async move {
            let why = if connect_now(phone, address, address.is_none()).await {
                String::new()
            } else {
                tr!("AdbCommands", "adb still doesn't reach %1.", name_of(phone))
            };
            change(phone, |entry| (entry.connecting, entry.connect_problem) = (false, why));
        });
    }
    Ok(())
}

/// Pairs adb with `phone` by the code it shows, at `address` or where adb finds that, and
/// then connects. What's wrong with what was typed, if so.
pub fn pair(phone: DeviceId, code: &str, address: &str) -> Result<(), String> {
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Err(tr!("AdbCommands", "The pairing code has 6 digits."));
    }
    let address = read_address(address)?;
    if begin_connecting(phone) {
        core_host::spawn(async move {
            let why = pair_now(phone, &code, address).await.err().unwrap_or_default();
            change(phone, |entry| (entry.connecting, entry.connect_problem) = (false, why));
        });
    }
    Ok(())
}

async fn pair_now(phone: DeviceId, code: &str, address: Option<SocketAddr>) -> Result<(), String> {
    let no_server = || tr!("AdbCommands", "adb isn't answering. Try again in a moment.");
    let node = core_host::node().ok_or_else(no_server)?;
    start_server().await;
    match node.adb_pair(phone, code, address).await {
        AdbPairing::Paired => {}
        AdbPairing::Refused => {
            return Err(tr!(
                "AdbCommands",
                "That didn't pair. Check the code, and keep it open on the phone."
            ));
        }
        AdbPairing::NotFound => {
            return Err(tr!(
                "AdbCommands",
                "NectarLink can't find the pairing screen. Type the address it shows under the code too."
            ));
        }
        AdbPairing::NoServer => return Err(no_server()),
    }
    for _ in 0..AFTER_PAIRING {
        if connect_now(phone, None, false).await {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    Err(tr!(
        "AdbCommands",
        "Paired, but adb doesn't reach %1 yet. Type the address at the top of its Wireless debugging page, then Connect.",
        name_of(phone)
    ))
}

/// Whether adb reaches `phone` once it was asked to connect: at `address`, and with
/// `usual_port` where phones listen that have adb on the older way.
async fn connect_now(phone: DeviceId, address: Option<SocketAddr>, usual_port: bool) -> bool {
    let Some(node) = core_host::node() else { return false };
    start_server().await;
    let mut look = look_for(&phone);
    if let Some(address) = address {
        look.addrs = vec![address];
    }
    look.usual_port = usual_port;
    let found = node.adb_phone_by(phone, look).await;
    keep_found(phone, &found);
    matches!(found, AdbPhone::Ready(_))
}

/// Starts the adb server unless one answers.
async fn start_server() {
    let server = nectarlink_core::configured_adb_server();
    let _ = tokio::task::spawn_blocking(move || nectarlink_core::start_adb_server(server)).await;
}

/// The user picked how commands reach `phone`, which adb has both ways: Wi-Fi, or the cable.
pub fn use_wireless(phone: DeviceId, wireless: bool) {
    change(phone, |entry| {
        entry.wireless = Some(wireless);
        entry.proved = None;
        entry.found = None;
    });
    if lock(&WATCHED).1 == Some(phone) {
        watch(Some(phone));
    }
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
        forget_notice();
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
                let is_new = asked.as_ref().is_none_or(|(then, _)| *then != listed);
                let (proved, dropped) = lock(&PHONES)
                    .get(&phone)
                    .map_or((None, false), |entry| (entry.proved.clone(), entry.dropped(&listed)));
                if dropped {
                    change(phone, |entry| entry.again = true);
                }
                let look = AdbLook { proved, ..look_for(&phone) };
                let found = node.adb_phone_by(phone, look).await;
                if *lock(&WATCHED) != (mark, Some(phone)) {
                    return;
                }
                keep_found(phone, &found);
                asked = Some((listed, Instant::now()));
                if is_new && let AdbPhone::Ready(proved) = &found {
                    let both = node.adb_other_way(phone, proved).await.is_some();
                    change(phone, |entry| entry.other_way = both);
                }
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
            let run = Arc::new(Run::new(By::Rule, "shell"));
            lock(&PHONES).entry(phone).or_default().begin(run.clone());
            ended(phone, &run, Last::Exit(Some(0)), None);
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
    fn a_command_goes_on_when_its_page_is_left() {
        let phone = DeviceId([0xAE; 32]);
        let run = Arc::new(Run::new(By::Page, "install"));
        lock(&PHONES).entry(phone).or_default().begin(run.clone());
        leave();
        assert!(!run.control.is_stopped());
        assert!(running_on().contains(&phone));
        assert_eq!(time(&phone), Duration::ZERO, "adb hasn't started");
        let _ = run.started.set(Instant::now());
        std::thread::sleep(Duration::from_millis(20));
        assert!(time(&phone) >= Duration::from_millis(20));
        stop(&phone);
        assert!(run.control.is_stopped());
        lock(&PHONES).remove(&phone);
    }

    #[test]
    fn a_notification_says_which_command_ended_and_nothing_of_whats_typed() {
        let took = Duration::from_secs(134);
        let done = notice("install", None, &Last::Exit(Some(0)), took, "Pixel").unwrap();
        assert_eq!(done, ("adb install is done".into(), "Pixel · 2:14".into()));
        let (title, body) =
            notice("pull", None, &Last::Exit(Some(1)), took + Duration::from_secs(3600), "Pixel").unwrap();
        assert_eq!((title.as_str(), body.as_str()), ("adb pull ended with exit code 1", "Pixel · 1:02:14"));
        let failed = notice("push", None, &Last::Failed("No adb.".into()), Duration::ZERO, "Pixel").unwrap();
        assert_eq!(failed, ("adb push didn't run".into(), "No adb.".into()));
        assert_eq!(notice("logcat", None, &Last::Stopped, took, "Pixel"), None);
    }

    /// What was there, what came after it and what the page cleared, in order.
    #[test]
    fn a_file_gets_all_the_output_until_its_ended() {
        let phone = DeviceId([0xAF; 32]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("logcat.txt");
        let (output, saving) = {
            let mut phones = lock(&PHONES);
            let entry = phones.entry(phone).or_default();
            entry.begin(Arc::new(Run::new(By::Rule, "logcat")));
            (entry.output.clone(), entry.saving.clone())
        };
        let print = |text: &str| take_output(&output, &saving, text.as_bytes());
        let becomes = |path: &Path, text: &str| {
            let until = Instant::now() + Duration::from_secs(20);
            while std::fs::read_to_string(path).unwrap_or_default() != text {
                assert!(Instant::now() < until, "{:?}", std::fs::read_to_string(path));
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        set_filter(&phone, "two");
        print("one\n");
        save_output(phone, path.clone());
        assert_eq!(view(&phone).saving.as_ref(), Some(&path));
        print("two\n");
        clear(&phone);
        print("three\n");
        stop_saving(&phone);
        print("four\n");
        assert_eq!(view(&phone).saving, None);
        becomes(&path, "one\ntwo\nthree\n");

        // A full one is given up on, and the command goes on.
        let full = dir.path().join("full.txt");
        save_output(phone, full.clone());
        lock(&saving).as_mut().unwrap().left = 3;
        print("five\n");
        assert_eq!(view(&phone).saving, None);
        print("six\n");
        becomes(&full, "three\nfour\n");

        // Once nothing runs, it's what is there.
        lock(&PHONES).get_mut(&phone).unwrap().run = None;
        let after = dir.path().join("after.txt");
        save_output(phone, after.clone());
        assert_eq!(view(&phone).saving, None);
        becomes(&after, "three\nfour\nfive\nsix\n");
        lock(&PHONES).remove(&phone);
    }

    /// Its writer would wait for more for as long as the app runs, with the file open.
    #[test]
    fn a_file_ends_with_its_phone() {
        let phone = DeviceId([0xB1; 32]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("logcat.txt");
        let (run, saving) = {
            let mut phones = lock(&PHONES);
            let entry = phones.entry(phone).or_default();
            let run = Arc::new(Run::new(By::Rule, "logcat"));
            take_output(&entry.begin(run.clone()), &entry.saving, b"one\n");
            (run, entry.saving.clone())
        };
        save_output(phone, path.clone());
        assert!(lock(&saving).is_some());
        on_event(&NodeEvent::DeviceRemoved(phone));
        assert!(lock(&saving).is_none());
        ended(phone, &run, Last::Stopped, None);
        // The writer lets go of it last.
        let until = Instant::now() + Duration::from_secs(20);
        while Arc::strong_count(&saving) > 1 {
            assert!(Instant::now() < until, "its thread still waits");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "one\n");
    }

    #[test]
    fn a_file_that_cant_be_written_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let (texts, to_write) = mpsc::channel();
        texts.send("one".to_owned()).unwrap();
        assert!(!write_file(&dir.path().join("no/such/folder.txt"), to_write, &SavingState::default()));
        assert!(texts.send("two".to_owned()).is_err(), "nothing waits for it");
    }

    #[test]
    fn a_saved_command_never_shows_in_a_log() {
        let saved = SavedAdbCommand {
            id: "adb-1".into(),
            name: "My secret".into(),
            command: "shell settings put secure token 1234".into(),
            commands: vec!["shell input text 1234".into()],
            keys: String::new(),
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
            let status = status(Some(&found), "Pixel", false);
            assert_eq!(status.kind, "todo", "{found:?}");
            assert!(!status.text.is_empty());
        }
        assert_eq!(status(None, "Pixel", false).kind, "looking");
    }

    #[test]
    fn a_list_stops_at_the_first_command_that_fails() {
        let list = Job::list(&["shell one".into(), "shell two".into(), "shell three".into()]).unwrap();
        let run_until = |failing: &str, how: Last| {
            let mut run = Run::new(By::Rule, "shell");
            run.of = 3;
            let mut ran = Vec::new();
            let last = in_order(&list, &run, |line, command| {
                assert_eq!(command.args[0], "shell");
                ran.push(line.to_owned());
                if line == failing { how.clone() } else { Last::Exit(Some(0)) }
            });
            (last, run.step(), ran.len())
        };
        assert_eq!(run_until("", Last::Nothing), (Last::Exit(Some(0)), Some((3, 3)), 3));
        for how in [Last::Exit(Some(1)), Last::Exit(None), Last::Stopped, Last::Failed("gone".into())] {
            assert_eq!(run_until("shell two", how.clone()), (how, Some((2, 3)), 2));
        }
        assert!(Job::list(&["shell id".into(), "kill-server".into()]).is_err(), "none of it runs");
        assert_eq!(Run::new(By::Page, "shell").step(), None);
    }

    #[test]
    fn a_list_is_saved_whole_and_keeps_its_id_when_its_changed() {
        let two = vec!["root".to_owned(), "remount".to_owned()];
        let saved = keep(Vec::new(), "", " Get in ", two.clone()).unwrap();
        assert_eq!((saved[0].name.as_str(), saved[0].command.as_str()), ("Get in", ""));
        assert_eq!(saved[0].commands, two);
        assert_eq!(saved[0].job().unwrap().commands.len(), 2);
        let id = saved[0].id.clone();
        // An older version finds nothing to run in it.
        assert!(adb_command::parse(&saved[0].command, true).is_err());

        let changed = keep(saved, &id, "", vec!["shell id".into()]).unwrap();
        assert_eq!(changed.len(), 1);
        assert_eq!((changed[0].id.as_str(), changed[0].name.as_str()), (id.as_str(), "shell id"));
        assert_eq!(changed[0].command, "shell id");
        assert!(changed[0].commands.is_empty() && !changed[0].job().unwrap().is_list);

        let full = vec![changed[0].clone(); MAX_SAVED];
        assert!(keep(full.clone(), "", "One more", two.clone()).is_err());
        assert!(keep(full, &id, "Changed", two).is_ok(), "one that's there can still change");
    }

    #[test]
    fn only_a_saved_command_with_keys_is_a_shortcut_and_it_keeps_them() {
        let list = keep(Vec::new(), "", "Update", vec!["push a /sdcard".into(), "reboot".into()]).unwrap();
        let mut saved = keep(list, "", "", vec!["devices".into()]).unwrap();
        assert!(shortcuts(true, &saved).is_empty(), "none until it's given some");
        saved[0].keys = "Ctrl+Alt+1".into();
        let [shortcut] = &shortcuts(true, &saved)[..] else { panic!("one") };
        assert_eq!((id_of(shortcut.number), shortcut.name.as_str()), (saved[0].id.clone(), "Update"));
        assert!(shortcuts(false, &saved).is_empty(), "nor while adb commands are off");
        // Changed on the page, it's still the same shortcut.
        let id = saved[0].id.clone();
        let saved = keep(saved, &id, "Restart", vec!["reboot".into()]).unwrap();
        assert_eq!((saved[0].keys.as_str(), saved[0].command.as_str()), ("Ctrl+Alt+1", "reboot"));
        // An ID this version doesn't make has no number, and does nothing.
        assert_eq!((number_of("adb-1"), number_of("x"), number_of("adb-z")), (Some(1), None, None));
    }

    #[test]
    fn a_saved_command_from_before_lists_is_read_as_it_was() {
        let old = r#"{"id":"adb-1","name":"Model","command":"shell getprop"}"#;
        let saved: SavedAdbCommand = serde_json::from_str(old).unwrap();
        assert!(saved.commands.is_empty());
        assert_eq!(serde_json::to_string(&saved).unwrap(), old);
    }

    /// Between two commands of a list the output says which one comes, on its own line.
    #[test]
    fn each_command_of_a_list_is_named_in_the_output() {
        let (output, saving) = (Mutex::new(Output::default()), Mutex::new(None));
        take_output(&output, &saving, b"uid=2000");
        print_line(&output, &saving, "$ adb reboot");
        assert_eq!(lock(&output).text(), "uid=2000\n$ adb reboot\n");
    }

    #[test]
    fn whats_held_for_its_names_can_run_or_be_cleared() {
        let phone = DeviceId([0xB2; 32]);
        let hold = || {
            let run = Arc::new(Run::new(By::Rule, "push"));
            lock(&PHONES).entry(phone).or_default().begin(run.clone());
            let bad = BadNames { shown: vec!["a:b".into()], count: 1 };
            ended(phone, &run, Last::Names(bad), Some(Job::of("push a:b /sdcard/").unwrap()));
        };
        let held = || lock(&PHONES).get(&phone).unwrap().held.is_some();
        hold();
        assert!(held() && matches!(view(&phone).last, Last::Names(_)));
        clear(&phone);
        assert!(!held());
        assert_eq!(view(&phone).last, Last::Nothing);
        // Another command takes its place.
        hold();
        lock(&PHONES).get_mut(&phone).unwrap().begin(Arc::new(Run::new(By::Rule, "shell")));
        assert!(!held());
        lock(&PHONES).remove(&phone);
    }

    #[test]
    fn an_address_is_read_with_or_without_its_port() {
        assert_eq!(read_address(" "), Ok(None));
        let at = |text: &str| read_address(text).ok().flatten().map(|addr| addr.to_string());
        assert_eq!(at(" 192.168.1.20:37123 ").as_deref(), Some("192.168.1.20:37123"));
        assert_eq!(at("192.168.1.20").as_deref(), Some("192.168.1.20:5555"));
        for wrong in ["my phone", "192.168.1", "192.168.1.20:", "192.168.1.20:99999"] {
            assert!(read_address(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_phone_that_was_there_over_wifi_is_known_by_its_address() {
        let proved = |serial: &str, wireless| ProvedAdb {
            serial: serial.into(),
            server: nectarlink_core::configured_adb_server(),
            wireless,
            transport: 4,
        };
        let listed = |state: &str| {
            nectarlink_adb::parse_devices_l(&format!("192.168.1.20:5555 {state} transport_id:4\n"))
        };
        let mut phone = Phone::default();
        assert!(phone.found_as(&AdbPhone::Ready(proved("192.168.1.20:5555", true))));
        assert_eq!(phone.address, Some("192.168.1.20:5555".parse().unwrap()));
        assert!(!phone.dropped(&listed("device")));
        assert!(phone.dropped(&listed("offline")) && phone.dropped(&[]));

        // It's kept while the phone is away, and after a cable.
        phone.other_way = true;
        assert!(phone.found_as(&AdbPhone::NotThere) && !phone.other_way);
        assert!(!phone.dropped(&[]), "said already");
        phone.again = true;
        assert!(phone.found_as(&AdbPhone::NotThere), "it's looked for no longer");
        phone.found_as(&AdbPhone::Ready(proved("PIXEL9", false)));
        assert!(phone.address.is_some() && !phone.dropped(&[]));
    }

    #[test]
    fn a_notification_says_how_far_a_list_came() {
        let took = Duration::from_secs(5);
        let done = notice("push", Some((3, 3)), &Last::Exit(Some(0)), took, "Pixel").unwrap();
        assert_eq!(done, ("Your list of adb commands is done".into(), "Pixel · 0:05".into()));
        let stopped = "Your list of adb commands stopped at command 2 of 3";
        for last in [Last::Exit(Some(1)), Last::Exit(None), Last::Failed("Gone.".into())] {
            assert_eq!(notice("push", Some((2, 3)), &last, took, "Pixel").unwrap().0, stopped);
        }
        let names = Last::Names(BadNames { shown: vec!["secret:plan".into()], count: 1 });
        let (title, body) = notice("push", None, &names, took, "Pixel").unwrap();
        assert!(!title.contains("secret") && !body.contains("secret"));
    }

    #[test]
    fn what_can_be_connected_from_the_page_says_so() {
        for (found, action) in [
            (AdbPhone::NotThere, "connect"),
            (AdbPhone::Offline, "connect"),
            (AdbPhone::WirelessRefused, "connect"),
            (AdbPhone::NoAnswer, "connect"),
            (AdbPhone::Unauthorized, ""),
            (AdbPhone::Off, "connection"),
        ] {
            assert_eq!(status(Some(&found), "Pixel", true).action, action, "{found:?}");
        }
        // With NectarLink open on it, opening it isn't what's missing.
        assert!(status(Some(&AdbPhone::NoAnswer), "Pixel", false).text.contains("open NectarLink"));
        assert!(!status(Some(&AdbPhone::NoAnswer), "Pixel", true).text.contains("open NectarLink"));
    }

    #[test]
    fn a_reason_names_the_word_it_is_about() {
        for (line, word) in [("kill-server", "kill-server"), ("-s X shell id", "-s"), ("emu kill", "emu")] {
            let refusal = adb_command::parse(line, cfg!(windows)).unwrap_err();
            assert!(refusal_text(&refusal).contains(word), "{line}");
        }
    }
}
