// SPDX-License-Identifier: GPL-3.0-or-later
//! Taps, keys and text on a HarmonyOS phone's mirrored screen through
//! Huawei's HDC tool (#541). HarmonyOS 5 and later run Android apps in a
//! container that won't run accessibility services, so the phone app can't
//! take this PC's input; the phone's own debugging bridge can.
//!
//! Off by default and set per phone in Settings › Control. The user picks
//! the `hdc` program (never bundled, never looked for on PATH) and the
//! phone it should reach; input for that phone's whole-screen window then
//! goes to `hdc -t <phone> shell <command>` instead of the phone app.
//!
//! Only fixed command templates with numbers and quoted text are ever sent:
//! nothing typed anywhere becomes a shell command of its own. Each command is
//! one short `hdc` run (the reporter measured that a kept-open shell saves
//! little), one at a time per phone; a gesture goes when the mouse is let
//! go, because a command takes about a fifth of a second.

use std::{
    collections::{HashMap, VecDeque},
    io::Read,
    net::SocketAddr,
    path::{Path, PathBuf},
    process::{Command as Process, Stdio},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, MIRROR_SCREEN, MirrorInput, TouchAction};
use serde::{Deserialize, Serialize};

use crate::{core_host, i18n::tr, mirror::Window, state::Changes};

// ---- What's saved ----

/// One phone's HDC setup.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    #[serde(default)]
    pub enabled: bool,
    /// The `hdc` program the user picked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<PathBuf>,
    /// The phone as HDC names it: a USB serial or a wireless `IP:port`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

impl Binding {
    /// Drops what can't be used: a program that isn't an `hdc` by absolute
    /// path, a target that could read as an option.
    fn sanitized(mut self) -> Binding {
        if self.program.as_deref().is_some_and(|p| program_problem_by_name(p).is_some()) {
            self.program = None;
        }
        if self.target.as_deref().is_some_and(|t| !valid_target(t)) {
            self.target = None;
        }
        self
    }

    /// Everything it needs to send input: on, a program and a phone.
    pub fn ready(&self) -> bool {
        self.enabled && self.program.is_some() && self.target.is_some()
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    /// By device ID.
    #[serde(default)]
    phones: HashMap<String, Binding>,
}

static SAVED: Mutex<Option<HashMap<String, Binding>>> = Mutex::new(None);

fn saved_path() -> PathBuf {
    core_host::host().data_dir.join("hdc.json")
}

fn with_saved<T>(f: impl FnOnce(&mut HashMap<String, Binding>) -> T) -> T {
    let mut lock = SAVED.lock().unwrap_or_else(|e| e.into_inner());
    let map = lock.get_or_insert_with(|| {
        std::fs::read_to_string(saved_path())
            .ok()
            .and_then(|s| serde_json::from_str::<Saved>(&s).ok())
            .map(|s| s.phones.into_iter().map(|(k, b)| (k, b.sanitized())).collect())
            .unwrap_or_default()
    });
    f(map)
}

fn save(map: &HashMap<String, Binding>) {
    let path = saved_path();
    let saved = Saved { phones: map.clone() };
    let Ok(json) = serde_json::to_string_pretty(&saved) else { return };
    let tmp = path.with_extension("json.tmp");
    let written = crate::settings::create_private_file(&tmp)
        .and_then(|mut file| std::io::Write::write_all(&mut file, json.as_bytes()));
    match written.and_then(|()| std::fs::rename(&tmp, &path)) {
        Ok(()) => {}
        Err(error) => tracing::warn!(%error, "couldn't save the HDC settings"),
    }
}

/// `device`'s HDC setup (all off for a phone never set up).
pub fn binding(device: &DeviceId) -> Binding {
    with_saved(|m| m.get(&device.to_string()).cloned().unwrap_or_default())
}

fn change(device: DeviceId, f: impl FnOnce(&mut Binding)) {
    with_saved(|m| {
        let key = device.to_string();
        let mut binding = m.get(&key).cloned().unwrap_or_default();
        f(&mut binding);
        if binding == Binding::default() {
            m.remove(&key);
        } else {
            m.insert(key, binding);
        }
        save(m);
    });
    core_host::host().hub.changed(Changes::MIRROR);
}

/// Turns HDC control for `device` on or off. Off stops whatever it's doing.
pub fn set_enabled(device: DeviceId, on: bool) {
    change(device, |b| b.enabled = on);
    if !on {
        stop_worker(&device);
    }
}

/// Uses the `hdc` at `path` for `device`, or says why it can't.
pub fn set_program(device: DeviceId, path: &Path) {
    if let Some(problem) = program_problem(path) {
        set_result(device, false, problem.describe());
        return;
    }
    change(device, |b| b.program = Some(path.to_owned()));
    stop_worker(&device);
    clear_result(device);
}

/// Sends `device`'s input to HDC's `target` (one `hdc list targets` gave).
pub fn set_target(device: DeviceId, target: &str) {
    if !valid_target(target) {
        return;
    }
    change(device, |b| b.target = Some(target.to_owned()));
    stop_worker(&device);
    clear_result(device);
}

/// A phone that went away forgets its HDC setup.
pub fn forget(device: DeviceId) {
    stop_worker(&device);
    let removed = with_saved(|m| {
        let removed = m.remove(&device.to_string()).is_some();
        if removed {
            save(m);
        }
        removed
    });
    if let Some(ui) = UI.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        ui.remove(&device);
    }
    if removed {
        core_host::host().hub.changed(Changes::MIRROR);
    }
}

/// Whether this PC sends `window`'s input through HDC: a phone's whole
/// screen, a phone that can't take input itself (`input.assist_blocked`),
/// and HDC on and set up for it.
pub fn controls(window: &Window) -> bool {
    window.session == MIRROR_SCREEN
        && binding(&window.device).ready()
        && crate::mirror::phone_input_blocked(&window.device)
}

// ---- Checks on what the user gives ----

/// Why a picked program can't be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramProblem {
    /// Not a full path.
    NotAbsolute,
    /// On a network share: it would run whatever someone else put there.
    NetworkShare,
    /// Not called `hdc` (`hdc.exe` on Windows).
    NotHdc,
    /// Isn't there.
    Missing,
}

impl ProgramProblem {
    pub fn describe(self) -> String {
        match self {
            ProgramProblem::NotAbsolute | ProgramProblem::Missing => {
                tr!("Hdc", "Couldn't find that program. Pick the hdc program again.")
            }
            ProgramProblem::NetworkShare => {
                tr!("Hdc", "Pick an hdc program on this PC, not on a network share.")
            }
            ProgramProblem::NotHdc => {
                tr!("Hdc", "That isn't the hdc program. Pick hdc from Huawei's command-line tools.")
            }
        }
    }
}

/// What can be told from the path alone.
fn program_problem_by_name(path: &Path) -> Option<ProgramProblem> {
    if !path.is_absolute() {
        return Some(ProgramProblem::NotAbsolute);
    }
    let text = path.to_string_lossy();
    if text.starts_with(r"\\") || text.starts_with("//") {
        return Some(ProgramProblem::NetworkShare);
    }
    let stem_is_hdc =
        path.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case("hdc"));
    let extension_fits = match path.extension().and_then(|e| e.to_str()) {
        None => true,
        Some(e) => cfg!(windows) && e.eq_ignore_ascii_case("exe"),
    };
    (!stem_is_hdc || !extension_fits).then_some(ProgramProblem::NotHdc)
}

/// Why `path` can't be used as the `hdc` program, if it can't.
pub fn program_problem(path: &Path) -> Option<ProgramProblem> {
    program_problem_by_name(path).or_else(|| (!path.is_file()).then_some(ProgramProblem::Missing))
}

/// A phone as HDC names it: a USB serial or `IP:port`, nothing that could
/// read as an option (a leading `-`), a space or a shell character.
pub fn valid_target(target: &str) -> bool {
    !target.is_empty()
        && target.len() <= 128
        && !target.starts_with('-')
        && target
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':' | b'[' | b']'))
}

/// A phone's wireless debugging address as `hdc tconn` takes it: an IP
/// address and a port, written the standard way. No host names, so nothing
/// is looked up or scanned.
pub fn wireless_address(text: &str) -> Option<String> {
    text.trim().parse::<SocketAddr>().ok().filter(|a| a.port() != 0).map(|a| a.to_string())
}

/// The phones in `hdc list targets` output: one per line, its first word.
/// "[Empty]" and hdc's own "[Fail]..." lines aren't phones.
pub fn parse_targets(output: &str) -> Vec<String> {
    let mut targets: Vec<String> = Vec::new();
    for line in output.lines() {
        let Some(first) = line.split_whitespace().next() else { continue };
        if first.starts_with('[') && !first.contains("]:") {
            continue;
        }
        if valid_target(first) && !targets.iter().any(|t| t == first) {
            targets.push(first.to_owned());
        }
    }
    targets
}

// ---- Commands ----

/// A point on the phone's screen, as fractions of its width and height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// One thing to do on the phone.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Tap(Point),
    /// Held still for this many milliseconds.
    LongPress(Point, u32),
    /// From one point to another over this many milliseconds.
    Swipe(Point, Point, u32),
    /// The mouse wheel at a point, in notches (positive: down / right).
    Scroll(Point, f32, f32),
    /// A HarmonyOS key code.
    Key(u16),
    Text(String),
}

impl Command {
    /// For logs: never the text.
    fn kind(&self) -> &'static str {
        match self {
            Command::Tap(_) => "tap",
            Command::LongPress(..) => "long press",
            Command::Swipe(..) => "swipe",
            Command::Scroll(..) => "scroll",
            Command::Key(_) => "key",
            Command::Text(_) => "text",
        }
    }
}

/// The HarmonyOS key code for a `mirror.input` key, where there is one
/// (`@ohos.multimodalInput.keyCode`). The rest aren't sent.
pub fn key_code(name: &str) -> Option<u16> {
    use nectarlink_core::mirror_keys as k;
    Some(match name {
        k::HOME => 1,
        k::BACK => 2,
        k::LOCK => 18,
        k::UP => 2012,
        k::DOWN => 2013,
        k::LEFT => 2014,
        k::RIGHT => 2015,
        k::TAB => 2049,
        // The PC's Enter, with "Enter sends messages" on: the phone's Enter
        // is what sends there.
        k::ENTER | k::SEND => 2054,
        k::BACKSPACE => 2055,
        k::DELETE => 2071,
        _ => return None,
    })
}

/// The notification shade: a swipe down from the top edge.
const SHADE_SWIPE: (Point, Point, u32) = (Point { x: 0.5, y: 0.0 }, Point { x: 0.5, y: 0.6 }, 300);

/// What a `mirror.input` key does through HDC, if anything.
pub fn key_command(name: &str) -> Option<Command> {
    if name == nectarlink_core::mirror_keys::NOTIFICATIONS {
        let (from, to, ms) = SHADE_SWIPE;
        return Some(Command::Swipe(from, to, ms));
    }
    key_code(name).map(Command::Key)
}

/// Most characters in one text command; longer text goes in pieces.
pub const MAX_TEXT_CHARS: usize = 200;

/// Typed text as commands: a new line is Enter and a tab is Tab, other
/// control characters are left out, and long text goes in pieces.
pub fn text_commands(text: &str) -> Vec<Command> {
    let mut out = Vec::new();
    let mut piece = String::new();
    let mut count = 0;
    let flush = |piece: &mut String, count: &mut usize, out: &mut Vec<Command>| {
        if !piece.is_empty() {
            out.push(Command::Text(std::mem::take(piece)));
        }
        *count = 0;
    };
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                flush(&mut piece, &mut count, &mut out);
                out.push(Command::Key(KEY_ENTER));
            }
            '\t' => {
                flush(&mut piece, &mut count, &mut out);
                out.push(Command::Key(KEY_TAB));
            }
            c if c.is_control() => {}
            c => {
                if count == MAX_TEXT_CHARS {
                    flush(&mut piece, &mut count, &mut out);
                }
                piece.push(c);
                count += 1;
            }
        }
    }
    flush(&mut piece, &mut count, &mut out);
    out
}

/// `text` for the phone's shell, in single quotes, where nothing is
/// expanded; a quote inside ends the quoting, adds one escaped, and starts
/// it again. `None` for text that can't be sent: empty, too long, or with a
/// control character.
pub fn quoted(text: &str) -> Option<String> {
    if text.is_empty() || text.chars().count() > MAX_TEXT_CHARS || text.chars().any(char::is_control) {
        return None;
    }
    Some(format!("'{}'", text.replace('\'', r"'\''")))
}

/// The phone's screen in pixels, the way round it's showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
}

impl Screen {
    /// The screen turned to match the stream: a landscape picture means a
    /// phone held sideways.
    pub fn oriented(self, stream: Option<(u32, u32)>) -> Screen {
        let Some((w, h)) = stream else { return self };
        if (w > h) != (self.width > self.height) && w != h {
            Screen { width: self.height, height: self.width }
        } else {
            self
        }
    }

    fn px(self, p: Point) -> (u32, u32) {
        let at = |v: f32, size: u32| {
            let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
            ((v * size as f32).round() as u32).min(size.saturating_sub(1))
        };
        (at(p.x, self.width), at(p.y, self.height))
    }
}

/// How far one wheel notch scrolls, as a share of the screen.
const SCROLL_STEP: f32 = 0.06;
/// The longest scroll one command makes, as a share of the screen.
const SCROLL_MAX: f32 = 0.5;
/// Slow enough not to fling.
const SCROLL_MS: u32 = 250;

/// The wheel as a finger: scrolling down moves the finger up.
pub fn scroll_swipe(at: Point, dx: f32, dy: f32) -> Option<(Point, Point, u32)> {
    let step = |d: f32| (d * SCROLL_STEP).clamp(-SCROLL_MAX, SCROLL_MAX);
    let (sx, sy) = (step(dx), step(dy));
    if !(sx.is_finite() && sy.is_finite()) || (sx == 0.0 && sy == 0.0) {
        return None;
    }
    let to = Point { x: (at.x - sx).clamp(0.0, 1.0), y: (at.y - sy).clamp(0.0, 1.0) };
    Some((at, to, SCROLL_MS))
}

/// How text reaches the focused field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextWay {
    /// `uitest uiInput text`: into what has the focus.
    AtFocus,
    /// `uitest uiInput inputText X Y`: taps the point first, for systems
    /// whose uitest doesn't have `text`.
    AtPoint(u32, u32),
}

/// The phone shell command for `command` on `screen`, or `None` when it
/// can't be sent (text that can't be quoted, a scroll that goes nowhere).
/// Numbers and quoted text only.
pub fn shell_line(command: &Command, screen: Screen, text: TextWay) -> Option<String> {
    Some(match command {
        Command::Tap(p) => {
            let (x, y) = screen.px(*p);
            format!("uinput -T -c {x} {y}")
        }
        Command::LongPress(p, ms) => {
            let (x, y) = screen.px(*p);
            format!("uinput -T -d {x} {y} -i {ms} -u {x} {y}")
        }
        Command::Swipe(from, to, ms) => {
            let (x1, y1) = screen.px(*from);
            let (x2, y2) = screen.px(*to);
            format!("uinput -T -m {x1} {y1} {x2} {y2} {ms}")
        }
        Command::Scroll(at, dx, dy) => {
            let (from, to, ms) = scroll_swipe(*at, *dx, *dy)?;
            return shell_line(&Command::Swipe(from, to, ms), screen, text);
        }
        Command::Key(code) => format!("uinput -K -d {code} -u {code}"),
        Command::Text(t) => {
            let q = quoted(t)?;
            match text {
                TextWay::AtFocus => format!("uitest uiInput text {q}"),
                TextWay::AtPoint(x, y) => format!("uitest uiInput inputText {x} {y} {q}"),
            }
        }
    })
}

/// What reads the phone's screen size.
const SCREEN_QUERY: &str = "hidumper -s RenderService -a screen";

/// The screen's size in `hidumper -s RenderService -a screen` output: the
/// first `WxH` after one of the names it's printed under, most telling
/// first (what's drawn, then the panel itself).
pub fn parse_screen_size(output: &str) -> Option<Screen> {
    const NAMES: [&str; 5] = [
        "render resolution",
        "render size",
        "physical screen resolution",
        "physical resolution",
        "activemode",
    ];
    for name in NAMES {
        for line in output.lines() {
            let lower = line.to_ascii_lowercase();
            if let Some(at) = lower.find(name)
                && let Some(screen) = first_size(&lower[at + name.len()..])
            {
                return Some(screen);
            }
        }
    }
    None
}

/// The first `<width>x<height>` in `text`, at sizes a phone's screen has.
fn first_size(text: &str) -> Option<Screen> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() && (i == 0 || !bytes[i - 1].is_ascii_digit()) {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'x' || bytes[i] == b'*') {
                let h_start = i + 1;
                let mut j = h_start;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                if let (Ok(w), Ok(h)) = (text[start..i].parse::<u32>(), text[h_start..j].parse::<u32>())
                    && (100..=10_000).contains(&w)
                    && (100..=10_000).contains(&h)
                {
                    return Some(Screen { width: w, height: h });
                }
            }
            continue;
        }
        i += 1;
    }
    None
}

/// The marker after each command, with the phone shell's exit code.
const EXIT_MARK: &str = "nl-exit:";

/// `line` with its exit code printed after it, so the PC can tell how it
/// went (`hdc shell` doesn't pass it back).
fn marked(line: &str) -> String {
    format!("{line}; echo {EXIT_MARK}$?")
}

/// How a command went, from `hdc`'s output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// The phone ran it and it failed: its exit code and first line.
    Failed(i32, String),
    /// HDC didn't reach the phone: its own first line.
    Unreachable(String),
}

/// Reads [`marked`] output.
pub fn outcome(output: &str) -> Outcome {
    let first = || {
        output
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with(EXIT_MARK))
            .map(|l| l.chars().take(200).collect::<String>())
            .unwrap_or_default()
    };
    let code = output.lines().rev().find_map(|l| l.trim().strip_prefix(EXIT_MARK).map(str::trim));
    match code.map(str::parse::<i32>) {
        Some(Ok(0)) => Outcome::Done,
        Some(Ok(code)) => Outcome::Failed(code, first()),
        Some(Err(_)) | None => Outcome::Unreachable(first()),
    }
}

/// Whether uitest said it doesn't know what it was asked: then text goes the
/// older way. Its exit code alone isn't trusted for this.
fn uitest_refused(output: &str) -> bool {
    let lower = output.to_ascii_lowercase();
    ["usage", "invalid", "not support", "unknown", "illegal"].iter().any(|w| lower.contains(w))
}

// ---- Touches into gestures ----

/// How far a finger moves before it's a swipe, as a share of the screen.
const MOVE_SLOP: f32 = 0.02;
/// Held this long without moving, it's a long press.
const LONG_PRESS_AFTER: Duration = Duration::from_millis(500);
/// A long press is held at least this long on the phone, and at most the other.
const LONG_PRESS_MIN_MS: u32 = 650;
const LONG_PRESS_MAX_MS: u32 = 3000;
/// A swipe takes at least this long on the phone (shorter flings), and at most the other.
const SWIPE_MIN_MS: u32 = 100;
const SWIPE_MAX_MS: u32 = 1000;

/// A finger on the window, turned into one gesture when it's lifted.
#[derive(Debug, Default)]
pub struct Finger {
    down: Option<(Point, Instant)>,
    last: Option<Point>,
}

impl Finger {
    /// The gesture a touch finishes, if it finishes one. An up with no down
    /// before it does nothing.
    pub fn touch(&mut self, action: TouchAction, at: Point, now: Instant) -> Option<Command> {
        match action {
            TouchAction::Down => {
                self.down = Some((at, now));
                self.last = Some(at);
                None
            }
            TouchAction::Move => {
                if self.down.is_some() {
                    self.last = Some(at);
                }
                None
            }
            TouchAction::Up => {
                let (start, when) = self.down.take()?;
                self.last = None;
                let held = now.saturating_duration_since(when);
                let ms = u32::try_from(held.as_millis()).unwrap_or(u32::MAX);
                let moved = (at.x - start.x).abs().max((at.y - start.y).abs()) > MOVE_SLOP;
                Some(if moved {
                    Command::Swipe(start, at, ms.clamp(SWIPE_MIN_MS, SWIPE_MAX_MS))
                } else if held >= LONG_PRESS_AFTER {
                    Command::LongPress(start, ms.clamp(LONG_PRESS_MIN_MS, LONG_PRESS_MAX_MS))
                } else {
                    Command::Tap(start)
                })
            }
        }
    }
}

// ---- The queue ----

/// Most commands waiting for one phone; past it the oldest that isn't typing goes.
pub const MAX_QUEUED: usize = 16;

/// HarmonyOS key codes for Enter and Tab, which typed text uses for line
/// breaks and tabs.
const KEY_ENTER: u16 = 2054;
const KEY_TAB: u16 = 2049;

/// Part of what's being typed: text, or the Enter and Tab between its lines and fields.
fn is_typing(command: &Command) -> bool {
    matches!(command, Command::Text(_) | Command::Key(KEY_ENTER | KEY_TAB))
}

/// Commands waiting for one phone, in order. Wheel notches at the same spot
/// and typed text join the one before them, so a burst is one command.
#[derive(Debug, Default)]
pub struct Queue {
    items: VecDeque<Command>,
    dropped: usize,
}

impl Queue {
    pub fn push(&mut self, command: Command) {
        match (self.items.back_mut(), &command) {
            (Some(Command::Scroll(at, dx, dy)), Command::Scroll(to, more_x, more_y))
                if (at.x - to.x).abs() <= MOVE_SLOP && (at.y - to.y).abs() <= MOVE_SLOP =>
            {
                *dx += more_x;
                *dy += more_y;
                return;
            }
            (Some(Command::Text(text)), Command::Text(more))
                if text.chars().count() + more.chars().count() <= MAX_TEXT_CHARS =>
            {
                text.push_str(more);
                return;
            }
            _ => {}
        }
        if self.items.len() >= MAX_QUEUED {
            // Typed or pasted text is never lost, its line breaks and tabs
            // included: the oldest other command makes room. Typing alone can
            // run past the limit, bounded by what was pasted.
            if let Some(i) = self.items.iter().position(|c| !is_typing(c)) {
                self.items.remove(i);
                self.dropped += 1;
            }
        }
        self.items.push_back(command);
    }

    pub fn pop(&mut self) -> Option<Command> {
        self.items.pop_front()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// How many were dropped since last asked.
    fn take_dropped(&mut self) -> usize {
        std::mem::take(&mut self.dropped)
    }
}

// ---- Input from the mirror window ----

static FINGERS: Mutex<Option<HashMap<DeviceId, Finger>>> = Mutex::new(None);

/// `window`'s input (one [`controls`]) for the phone, through HDC.
pub fn input(window: Window, input: MirrorInput) {
    let commands: Vec<Command> = match input {
        MirrorInput::Touch { action, x, y, pointer: 0 } => {
            let mut fingers = FINGERS.lock().unwrap_or_else(|e| e.into_inner());
            let finger = fingers.get_or_insert_with(HashMap::new).entry(window.device).or_default();
            finger.touch(action, Point { x, y }, Instant::now()).into_iter().collect()
        }
        // One finger only: HDC's touches are whole gestures.
        MirrorInput::Touch { .. } | MirrorInput::Gamepad { .. } => Vec::new(),
        MirrorInput::Scroll { x, y, dx, dy } => vec![Command::Scroll(Point { x, y }, dx, dy)],
        MirrorInput::Key { key } => match key_command(&key) {
            Some(command) => vec![command],
            None => {
                tracing::debug!(%key, "HDC has no such key; skipped");
                Vec::new()
            }
        },
        MirrorInput::Text { text } => text_commands(&text),
    };
    if commands.is_empty() {
        return;
    }
    let worker = worker(window.device);
    {
        let mut queue = worker.queue.lock().unwrap_or_else(|e| e.into_inner());
        for command in commands {
            queue.push(command);
        }
        let dropped = queue.take_dropped();
        if dropped > 0 {
            tracing::info!(dropped, "HDC fell behind; dropped the oldest input");
        }
    }
    worker.wake.notify_one();
}

/// The phone's screen is showing through HDC: says so, and reads its screen
/// size now so the first tap doesn't wait for it.
pub fn showing(window: Window) {
    crate::mirror::set_notice(window, tr!("Mirror", "Controlling through HDC"));
    let worker = worker(window.device);
    worker.prepare.store(true, Ordering::Relaxed);
    worker.wake.notify_one();
}

/// The window closed: nothing more goes to the phone.
pub fn window_closed(device: DeviceId) {
    stop_worker(&device);
    if let Some(fingers) = FINGERS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        fingers.remove(&device);
    }
}

// ---- Running hdc ----

/// The longest one `hdc` run may take.
const RUN_LIMIT: Duration = Duration::from_secs(10);
/// The most of its output that's read.
const OUTPUT_LIMIT: u64 = 256 * 1024;

#[derive(Debug)]
enum RunError {
    Spawn(std::io::Error),
    TimedOut,
    Stopped,
}

impl RunError {
    fn describe(&self) -> String {
        match self {
            RunError::Spawn(e) => {
                tracing::debug!(kind = ?e.kind(), "hdc: couldn't run the program");
                tr!("Hdc", "Couldn't run the hdc program.")
            }
            RunError::TimedOut => tr!("Hdc", "HDC didn't answer in time."),
            RunError::Stopped => String::new(),
        }
    }
}

/// Runs `program` with `args` and returns what it printed (both streams),
/// within [`RUN_LIMIT`]. `stop` ends it early.
fn run(program: &Path, args: &[&str], stop: Option<&AtomicBool>) -> Result<String, RunError> {
    let mut command = Process::new(program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(RunError::Spawn)?;
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        nectarlink_core::threads::spawn("hdc-output", move || {
            let mut text = Vec::new();
            if let Some(pipe) = pipe {
                let _ = pipe.take(OUTPUT_LIMIT).read_to_end(&mut text);
            }
            text
        })
    };
    let stdout = read(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let stderr = read(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let deadline = Instant::now() + RUN_LIMIT;
    let ended = loop {
        match child.try_wait() {
            Ok(Some(_)) => break Ok(()),
            Ok(None) if stop.is_some_and(|s| s.load(Ordering::Relaxed)) => break Err(RunError::Stopped),
            Ok(None) if Instant::now() >= deadline => break Err(RunError::TimedOut),
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => break Err(RunError::Spawn(e)),
        }
    };
    if ended.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let mut text = Vec::new();
    for reader in [stdout, stderr].into_iter().flatten() {
        if let Ok(part) = reader.join() {
            text.extend(part);
            text.push(b'\n');
        }
    }
    ended.map(|()| String::from_utf8_lossy(&text).into_owned())
}

/// Runs one phone shell `line` on `target`, marked so its exit code comes back.
fn run_line(
    program: &Path,
    target: &str,
    line: &str,
    stop: Option<&AtomicBool>,
) -> Result<Outcome, RunError> {
    let line = marked(line);
    run(program, &["-t", target, "shell", &line], stop).map(|out| outcome(&out))
}

/// [`run_line`], and for a wireless phone HDC lost, one `hdc tconn` and a
/// second try.
fn run_line_reconnecting(
    program: &Path,
    target: &str,
    line: &str,
    stop: Option<&AtomicBool>,
) -> Result<(Outcome, String), RunError> {
    let marked_line = marked(line);
    let args = ["-t", target, "shell", marked_line.as_str()];
    let out = run(program, &args, stop)?;
    let first = outcome(&out);
    if matches!(first, Outcome::Unreachable(_)) && wireless_address(target).is_some() {
        tracing::info!("HDC lost the phone's wireless connection; connecting again");
        run(program, &["tconn", target], stop)?;
        let out = run(program, &args, stop)?;
        return Ok((outcome(&out), out));
    }
    Ok((first, out))
}

// ---- One phone's worker ----

struct Worker {
    queue: Mutex<Queue>,
    wake: Condvar,
    /// Read the screen size before anything else.
    prepare: AtomicBool,
    stop: AtomicBool,
}

static WORKERS: Mutex<Option<HashMap<DeviceId, Arc<Worker>>>> = Mutex::new(None);

/// How long a worker waits with nothing to do before it ends.
const IDLE_END: Duration = Duration::from_secs(60);

fn worker(device: DeviceId) -> Arc<Worker> {
    let mut workers = WORKERS.lock().unwrap_or_else(|e| e.into_inner());
    let map = workers.get_or_insert_with(HashMap::new);
    if let Some(worker) = map.get(&device) {
        return worker.clone();
    }
    let worker = Arc::new(Worker {
        queue: Mutex::new(Queue::default()),
        wake: Condvar::new(),
        prepare: AtomicBool::new(false),
        stop: AtomicBool::new(false),
    });
    let running = worker.clone();
    if nectarlink_core::threads::spawn("hdc-input", move || work(device, &running)).is_some() {
        map.insert(device, worker.clone());
    }
    worker
}

fn stop_worker(device: &DeviceId) {
    let worker = WORKERS.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.remove(device));
    if let Some(worker) = worker {
        worker.stop.store(true, Ordering::Relaxed);
        worker.queue.lock().unwrap_or_else(|e| e.into_inner()).clear();
        worker.wake.notify_all();
    }
}

/// Leaves the worker map, unless another worker took its place already.
fn retire(device: DeviceId, worker: &Arc<Worker>) {
    let mut workers = WORKERS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(map) = workers.as_mut()
        && map.get(&device).is_some_and(|w| Arc::ptr_eq(w, worker))
    {
        map.remove(&device);
    }
}

/// Notices about HDC trouble go up at most this often.
const TROUBLE_EVERY: Duration = Duration::from_secs(10);

fn work(device: DeviceId, worker: &Arc<Worker>) {
    let window = Window::screen(device);
    let mut screen: Option<Screen> = None;
    let mut text_way_point = false;
    let mut last_tap: Option<(u32, u32)> = None;
    let mut last_trouble: Option<Instant> = None;
    let trouble = |text: String, last: &mut Option<Instant>| {
        if last.is_none_or(|t| t.elapsed() >= TROUBLE_EVERY) {
            *last = Some(Instant::now());
            crate::mirror::set_notice(window, text);
        }
    };
    loop {
        let next = {
            let mut queue = worker.queue.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if worker.stop.load(Ordering::Relaxed) {
                    return;
                }
                if worker.prepare.swap(false, Ordering::Relaxed) && screen.is_none() {
                    break None;
                }
                if let Some(command) = queue.pop() {
                    break Some(command);
                }
                let (lock, waited) =
                    worker.wake.wait_timeout(queue, IDLE_END).unwrap_or_else(|e| e.into_inner());
                queue = lock;
                if waited.timed_out() && queue.is_empty() && !worker.prepare.load(Ordering::Relaxed) {
                    drop(queue);
                    retire(device, worker);
                    return;
                }
            }
        };
        let binding = binding(&device);
        let (Some(program), Some(target), true) =
            (binding.program.clone(), binding.target.clone(), binding.enabled)
        else {
            worker.queue.lock().unwrap_or_else(|e| e.into_inner()).clear();
            continue;
        };
        if screen.is_none() {
            match run_line_reconnecting(&program, &target, SCREEN_QUERY, Some(&worker.stop)) {
                Ok((Outcome::Done, out)) => match parse_screen_size(&out) {
                    Some(size) => {
                        tracing::info!(
                            width = size.width,
                            height = size.height,
                            "HDC read the phone's screen size"
                        );
                        screen = Some(size);
                    }
                    None => {
                        tracing::warn!("HDC's screen report has no size this version reads");
                        trouble(
                            tr!("Mirror", "Couldn't read the phone's screen size through HDC."),
                            &mut last_trouble,
                        );
                    }
                },
                Ok((Outcome::Unreachable(_), _)) => {
                    trouble(cant_see(device), &mut last_trouble);
                }
                Ok((Outcome::Failed(code, _), _)) => {
                    tracing::warn!(code, "HDC couldn't read the phone's screen size");
                    trouble(
                        tr!("Mirror", "Couldn't read the phone's screen size through HDC."),
                        &mut last_trouble,
                    );
                }
                Err(RunError::Stopped) => return,
                Err(error) => {
                    tracing::warn!(?error, "couldn't run hdc");
                    trouble(error.describe(), &mut last_trouble);
                }
            }
            if screen.is_none() {
                // Nothing can be placed without it: what's waiting goes.
                worker.queue.lock().unwrap_or_else(|e| e.into_inner()).clear();
                continue;
            }
        }
        let Some(command) = next else { continue };
        let Some(size) = screen.map(|s| s.oriented(crate::mirror::stream_size(&window))) else { continue };
        if let Command::Tap(p) | Command::LongPress(p, _) = &command {
            last_tap = Some(size.px(*p));
        }
        let way = match (text_way_point, last_tap) {
            (true, Some((x, y))) => TextWay::AtPoint(x, y),
            _ => TextWay::AtFocus,
        };
        let Some(line) = shell_line(&command, size, way) else { continue };
        let started = Instant::now();
        let result = run_line_reconnecting(&program, &target, &line, Some(&worker.stop));
        match result {
            Ok((Outcome::Done, out))
                if matches!(command, Command::Text(_)) && way == TextWay::AtFocus && uitest_refused(&out) =>
            {
                // An older uitest without `text`: type at the last tap instead.
                text_way_point = true;
                if let Some((x, y)) = last_tap
                    && let Some(line) = shell_line(&command, size, TextWay::AtPoint(x, y))
                {
                    let _ = run_line(&program, &target, &line, Some(&worker.stop));
                }
            }
            Ok((Outcome::Done, _)) => {
                tracing::trace!(
                    kind = command.kind(),
                    ms = started.elapsed().as_millis() as u64,
                    "HDC input sent"
                );
            }
            Ok((Outcome::Failed(code, first), _)) => {
                if matches!(command, Command::Text(_)) && way == TextWay::AtFocus && last_tap.is_some() {
                    // Same as above, where uitest says so by its exit code.
                    text_way_point = true;
                    if let Some((x, y)) = last_tap
                        && let Some(line) = shell_line(&command, size, TextWay::AtPoint(x, y))
                    {
                        let _ = run_line(&program, &target, &line, Some(&worker.stop));
                    }
                    continue;
                }
                tracing::warn!(kind = command.kind(), code, "the phone didn't take an HDC command");
                trouble(tr!("Mirror", "HDC didn't take that: %1", first), &mut last_trouble);
            }
            Ok((Outcome::Unreachable(_), _)) => {
                worker.queue.lock().unwrap_or_else(|e| e.into_inner()).clear();
                trouble(cant_see(device), &mut last_trouble);
            }
            Err(RunError::Stopped) => return,
            Err(error) => {
                tracing::warn!(?error, kind = command.kind(), "couldn't run hdc");
                worker.queue.lock().unwrap_or_else(|e| e.into_inner()).clear();
                trouble(error.describe(), &mut last_trouble);
            }
        }
    }
}

fn cant_see(device: DeviceId) -> String {
    let name = core_host::host().hub.read(|s| s.name_of(&device).unwrap_or_default());
    tr!("Mirror", "HDC can't see %1. Check the cable or the wireless address in Settings.", name)
}

// ---- Settings: phones, wireless, test ----

/// What Settings shows for one phone while it does something.
#[derive(Debug, Clone, Default)]
pub struct Ui {
    /// The phones `hdc list targets` gave, once asked.
    pub targets: Option<Vec<String>>,
    /// "", "listing", "connecting" or "testing".
    pub busy: &'static str,
    /// The last test or problem: worked, and what to say.
    pub result: Option<(bool, String)>,
}

static UI: Mutex<Option<HashMap<DeviceId, Ui>>> = Mutex::new(None);

/// `device`'s Settings state.
pub fn ui(device: &DeviceId) -> Ui {
    UI.lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(device).cloned())
        .unwrap_or_default()
}

fn with_ui(device: DeviceId, f: impl FnOnce(&mut Ui)) {
    {
        let mut lock = UI.lock().unwrap_or_else(|e| e.into_inner());
        f(lock.get_or_insert_with(HashMap::new).entry(device).or_default());
    }
    core_host::host().hub.changed(Changes::MIRROR);
}

fn set_result(device: DeviceId, ok: bool, text: String) {
    with_ui(device, |u| u.result = Some((ok, text)));
}

fn clear_result(device: DeviceId) {
    with_ui(device, |u| u.result = None);
}

/// Starts `job` on its own thread with `busy` showing, unless one runs.
fn busy_job(device: DeviceId, busy: &'static str, job: impl FnOnce(&Path) + Send + 'static) {
    let Some(program) = binding(&device).program else {
        set_result(device, false, tr!("Hdc", "Pick the hdc program first."));
        return;
    };
    let mut started = false;
    with_ui(device, |u| {
        if u.busy.is_empty() {
            u.busy = busy;
            u.result = None;
            started = true;
        }
    });
    if !started {
        return;
    }
    let ran = nectarlink_core::threads::spawn("hdc-settings", move || {
        job(&program);
        with_ui(device, |u| u.busy = "");
    });
    if ran.is_none() {
        with_ui(device, |u| u.busy = "");
    }
}

/// Lists the phones HDC sees (`hdc list targets`).
pub fn refresh_targets(device: DeviceId) {
    busy_job(device, "listing", move |program| match run(program, &["list", "targets"], None) {
        Ok(out) => {
            let targets = parse_targets(&out);
            with_ui(device, |u| u.targets = Some(targets));
        }
        Err(error) => set_result(device, false, error.describe()),
    });
}

/// Connects HDC to a phone's wireless debugging address (`hdc tconn`) and
/// uses it for `device`.
pub fn add_wireless(device: DeviceId, address: &str) {
    let Some(address) = wireless_address(address) else {
        set_result(
            device,
            false,
            tr!("Hdc", "Type the address as the phone shows it, like 192.168.1.20:5555."),
        );
        return;
    };
    busy_job(device, "connecting", move |program| match run(program, &["tconn", &address], None) {
        Ok(out) if !out.contains("[Fail]") => {
            change(device, |b| b.target = Some(address.clone()));
            stop_worker(&device);
            let targets = run(program, &["list", "targets"], None).map(|out| parse_targets(&out)).ok();
            with_ui(device, |u| {
                let mut list = targets.unwrap_or_default();
                if !list.contains(&address) {
                    list.push(address.clone());
                }
                u.targets = Some(list);
            });
        }
        Ok(out) => set_result(device, false, first_line(&out)),
        Err(error) => set_result(device, false, error.describe()),
    });
}

/// Presses Home on the phone through HDC and says how it went.
pub fn test(device: DeviceId) {
    let Some(target) = binding(&device).target else {
        set_result(device, false, tr!("Hdc", "Choose the phone first."));
        return;
    };
    busy_job(device, "testing", move |program| {
        let home = shell_line(&Command::Key(1), Screen { width: 1, height: 1 }, TextWay::AtFocus);
        let result = home.map(|line| run_line_reconnecting(program, &target, &line, None));
        match result {
            Some(Ok((Outcome::Done, _))) => set_result(device, true, tr!("Hdc", "Worked")),
            Some(Ok((Outcome::Failed(_, first) | Outcome::Unreachable(first), _))) => {
                let text = if first.is_empty() { tr!("Hdc", "HDC couldn't reach the phone.") } else { first };
                set_result(device, false, text);
            }
            Some(Err(error)) => set_result(device, false, error.describe()),
            None => {}
        }
    });
}

fn first_line(out: &str) -> String {
    out.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.chars().take(200).collect())
        .unwrap_or_else(|| tr!("Hdc", "HDC couldn't reach the phone."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    const SCREEN: Screen = Screen { width: 1316, height: 2832 };

    #[test]
    fn targets_come_from_each_line_and_never_from_hdcs_own_words() {
        let out = "FMR0223C13000649\n192.168.1.20:5555\tConnected\n\n[Empty]\n[Fail]Something\n-evil\nFMR0223C13000649\n";
        assert_eq!(parse_targets(out), ["FMR0223C13000649", "192.168.1.20:5555"]);
        assert!(parse_targets("[Empty]\n").is_empty());
        assert_eq!(parse_targets("[fe80::1]:5555\n"), ["[fe80::1]:5555"]);
    }

    #[test]
    fn a_target_cant_be_an_option_or_carry_shell_characters() {
        assert!(valid_target("FMR0223C13000649"));
        assert!(valid_target("192.168.1.20:5555"));
        assert!(!valid_target(""));
        assert!(!valid_target("-s"));
        assert!(!valid_target("a b"));
        assert!(!valid_target("a;reboot"));
        assert!(!valid_target("a$(x)"));
        assert!(!valid_target(&"a".repeat(129)));
    }

    #[test]
    fn a_wireless_address_is_an_ip_and_a_port() {
        assert_eq!(wireless_address(" 192.168.1.20:5555 ").as_deref(), Some("192.168.1.20:5555"));
        assert_eq!(wireless_address("[fe80::1]:5555").as_deref(), Some("[fe80::1]:5555"));
        assert_eq!(wireless_address("192.168.1.20"), None);
        assert_eq!(wireless_address("192.168.1.20:0"), None);
        assert_eq!(wireless_address("phone.local:5555"), None);
        assert_eq!(wireless_address("1.2.3.4:5555; reboot"), None);
    }

    #[test]
    fn only_an_hdc_by_full_path_and_off_network_shares_is_used() {
        assert_eq!(program_problem_by_name(Path::new("hdc")), Some(ProgramProblem::NotAbsolute));
        if cfg!(windows) {
            assert_eq!(program_problem_by_name(Path::new(r"C:\tools\hdc.exe")), None);
            assert_eq!(program_problem_by_name(Path::new(r"C:\tools\HDC.EXE")), None);
            assert_eq!(program_problem_by_name(Path::new(r"C:\tools\adb.exe")), Some(ProgramProblem::NotHdc));
            assert_eq!(program_problem_by_name(Path::new(r"C:\tools\hdc.bat")), Some(ProgramProblem::NotHdc));
            assert_eq!(
                program_problem_by_name(Path::new(r"\\server\share\hdc.exe")),
                Some(ProgramProblem::NetworkShare)
            );
        } else {
            assert_eq!(program_problem_by_name(Path::new("/opt/hdc/hdc")), None);
            assert_eq!(program_problem_by_name(Path::new("/opt/hdc/hdc.exe")), Some(ProgramProblem::NotHdc));
            assert_eq!(program_problem_by_name(Path::new("/opt/hdc/sh")), Some(ProgramProblem::NotHdc));
            assert_eq!(
                program_problem_by_name(Path::new("//server/share/hdc")),
                Some(ProgramProblem::NetworkShare)
            );
        }
    }

    #[test]
    fn a_saved_setup_loses_what_cant_be_used() {
        let binding =
            Binding { enabled: true, program: Some(PathBuf::from("hdc")), target: Some("-t".into()) }
                .sanitized();
        assert_eq!(binding, Binding { enabled: true, program: None, target: None });
        assert!(!binding.ready());
        let json = r#"{"phones":{"ab":{"enabled":true,"target":"FMR0223"}}}"#;
        let saved: Saved = serde_json::from_str(json).unwrap();
        assert_eq!(saved.phones["ab"].target.as_deref(), Some("FMR0223"));
        assert_eq!(saved.phones["ab"].program, None);
    }

    #[test]
    fn text_is_single_quoted_so_the_shell_expands_nothing() {
        assert_eq!(quoted("hello").as_deref(), Some("'hello'"));
        assert_eq!(quoted("$(reboot)").as_deref(), Some("'$(reboot)'"));
        assert_eq!(quoted("`id` $HOME \"x\" \\n").as_deref(), Some("'`id` $HOME \"x\" \\n'"));
        assert_eq!(quoted("it's").as_deref(), Some(r"'it'\''s'"));
        assert_eq!(quoted("你好 👋").as_deref(), Some("'你好 👋'"));
        assert_eq!(quoted(""), None);
        assert_eq!(quoted("a\nb"), None);
        assert_eq!(quoted("a\u{1b}b"), None);
        assert!(quoted(&"a".repeat(MAX_TEXT_CHARS)).is_some());
        assert_eq!(quoted(&"a".repeat(MAX_TEXT_CHARS + 1)), None);
    }

    #[test]
    fn typed_text_splits_at_new_lines_tabs_and_length() {
        assert_eq!(
            text_commands("ab\r\ncd\tx\u{7}"),
            [
                Command::Text("ab".into()),
                Command::Key(2054),
                Command::Text("cd".into()),
                Command::Key(2049),
                Command::Text("x".into()),
            ]
        );
        assert_eq!(text_commands("\n"), [Command::Key(2054)]);
        let long = "é".repeat(MAX_TEXT_CHARS + 5);
        let pieces = text_commands(&long);
        assert_eq!(pieces.len(), 2);
        assert!(pieces.iter().all(|c| matches!(c, Command::Text(t) if quoted(t).is_some())));
        assert!(text_commands("\u{1}").is_empty());
    }

    #[test]
    fn commands_are_fixed_templates_with_numbers() {
        let at = TextWay::AtFocus;
        assert_eq!(shell_line(&Command::Tap(p(0.5, 0.5)), SCREEN, at).unwrap(), "uinput -T -c 658 1416");
        assert_eq!(shell_line(&Command::Tap(p(1.0, 1.0)), SCREEN, at).unwrap(), "uinput -T -c 1315 2831");
        assert_eq!(shell_line(&Command::Tap(p(f32::NAN, -1.0)), SCREEN, at).unwrap(), "uinput -T -c 0 0");
        assert_eq!(
            shell_line(&Command::LongPress(p(0.0, 0.0), 650), SCREEN, at).unwrap(),
            "uinput -T -d 0 0 -i 650 -u 0 0"
        );
        assert_eq!(
            shell_line(&Command::Swipe(p(0.5, 0.8), p(0.5, 0.2), 300), SCREEN, at).unwrap(),
            "uinput -T -m 658 2266 658 566 300"
        );
        assert_eq!(shell_line(&Command::Key(1), SCREEN, at).unwrap(), "uinput -K -d 1 -u 1");
        assert_eq!(shell_line(&Command::Text("hi".into()), SCREEN, at).unwrap(), "uitest uiInput text 'hi'");
        assert_eq!(
            shell_line(&Command::Text("hi".into()), SCREEN, TextWay::AtPoint(10, 20)).unwrap(),
            "uitest uiInput inputText 10 20 'hi'"
        );
        assert_eq!(shell_line(&Command::Text("a\nb".into()), SCREEN, at), None);
        assert_eq!(marked("uinput -K -d 1 -u 1"), "uinput -K -d 1 -u 1; echo nl-exit:$?");
    }

    #[test]
    fn keys_map_to_harmonyos_codes_and_the_rest_are_skipped() {
        assert_eq!(key_command("home"), Some(Command::Key(1)));
        assert_eq!(key_command("back"), Some(Command::Key(2)));
        assert_eq!(key_command("enter"), Some(Command::Key(2054)));
        assert_eq!(key_command("send"), Some(Command::Key(2054)));
        assert_eq!(key_command("backspace"), Some(Command::Key(2055)));
        assert_eq!(key_command("lock"), Some(Command::Key(18)));
        assert!(matches!(key_command("notifications"), Some(Command::Swipe(..))));
        assert_eq!(key_command("recents"), None);
        assert_eq!(key_command("copy"), None);
        assert_eq!(key_command("whatever"), None);
    }

    #[test]
    fn the_wheel_is_a_short_slow_swipe_the_other_way() {
        let (from, to, ms) = scroll_swipe(p(0.5, 0.5), 0.0, 1.0).unwrap();
        assert_eq!(from, p(0.5, 0.5));
        assert!((to.y - 0.44).abs() < 1e-6 && to.x == 0.5);
        assert_eq!(ms, SCROLL_MS);
        let (_, to, _) = scroll_swipe(p(0.5, 0.9), 0.0, -100.0).unwrap();
        assert_eq!(to.y, 1.0);
        let (_, to, _) = scroll_swipe(p(0.5, 0.5), 0.0, 100.0).unwrap();
        assert_eq!(to.y, 0.0);
        assert_eq!(scroll_swipe(p(0.5, 0.5), 0.0, 0.0), None);
        assert_eq!(scroll_swipe(p(0.5, 0.5), f32::NAN, 1.0), None);
    }

    #[test]
    fn a_finger_becomes_one_gesture_when_its_lifted() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let mut f = Finger::default();
        assert_eq!(f.touch(TouchAction::Down, p(0.3, 0.3), t0), None);
        assert_eq!(f.touch(TouchAction::Up, p(0.305, 0.3), ms(80)), Some(Command::Tap(p(0.3, 0.3))));
        // The mirror window's long press: down, 650 ms, up.
        f.touch(TouchAction::Down, p(0.3, 0.3), t0);
        assert_eq!(
            f.touch(TouchAction::Up, p(0.3, 0.3), ms(650)),
            Some(Command::LongPress(p(0.3, 0.3), 650))
        );
        f.touch(TouchAction::Down, p(0.3, 0.3), t0);
        assert_eq!(
            f.touch(TouchAction::Up, p(0.3, 0.3), ms(60_000)),
            Some(Command::LongPress(p(0.3, 0.3), 3000))
        );
        // A drag: from where it went down to where it came up.
        f.touch(TouchAction::Down, p(0.5, 0.8), t0);
        assert_eq!(f.touch(TouchAction::Move, p(0.5, 0.6), ms(100)), None);
        assert_eq!(
            f.touch(TouchAction::Up, p(0.5, 0.2), ms(400)),
            Some(Command::Swipe(p(0.5, 0.8), p(0.5, 0.2), 400))
        );
        f.touch(TouchAction::Down, p(0.5, 0.8), t0);
        assert_eq!(
            f.touch(TouchAction::Up, p(0.5, 0.2), ms(20)),
            Some(Command::Swipe(p(0.5, 0.8), p(0.5, 0.2), 100))
        );
        f.touch(TouchAction::Down, p(0.5, 0.8), t0);
        assert_eq!(
            f.touch(TouchAction::Up, p(0.5, 0.2), ms(9000)),
            Some(Command::Swipe(p(0.5, 0.8), p(0.5, 0.2), 1000))
        );
        // Asking the phone for control sends a lone up: nothing happens.
        assert_eq!(f.touch(TouchAction::Up, p(0.5, 0.5), ms(10)), None);
        assert_eq!(f.touch(TouchAction::Move, p(0.5, 0.5), ms(10)), None);
    }

    #[test]
    fn the_queue_joins_bursts_and_drops_the_oldest_past_its_limit() {
        let mut q = Queue::default();
        q.push(Command::Scroll(p(0.5, 0.5), 0.0, 1.0));
        q.push(Command::Scroll(p(0.505, 0.5), 0.0, 2.0));
        q.push(Command::Text("a".into()));
        q.push(Command::Text("b".into()));
        assert_eq!(q.pop(), Some(Command::Scroll(p(0.5, 0.5), 0.0, 3.0)));
        assert_eq!(q.pop(), Some(Command::Text("ab".into())));
        assert_eq!(q.pop(), None);

        q.push(Command::Text("a".repeat(MAX_TEXT_CHARS)));
        q.push(Command::Text("b".into()));
        assert_eq!(q.items.len(), 2);
        q.clear();

        for i in 0..MAX_QUEUED + 3 {
            q.push(Command::Key(i as u16));
        }
        assert_eq!(q.items.len(), MAX_QUEUED);
        assert_eq!(q.take_dropped(), 3);
        assert_eq!(q.take_dropped(), 0);
        assert_eq!(q.pop(), Some(Command::Key(3)));
    }

    #[test]
    fn a_long_paste_reaches_the_phone_whole() {
        let mut q = Queue::default();
        // Something already waiting, then a paste far over the limit in pieces.
        q.push(Command::Key(1));
        let text: String = (0..4_000).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
        for piece in text_commands(&text) {
            q.push(piece);
        }
        let mut typed = String::new();
        while let Some(c) = q.pop() {
            if let Command::Text(t) = c {
                typed.push_str(&t);
            }
        }
        assert_eq!(typed, text);
        // Only the key made room.
        assert_eq!(q.take_dropped(), 1);
    }

    #[test]
    fn a_long_paste_keeps_its_line_breaks_and_tabs() {
        let mut q = Queue::default();
        q.push(Command::Tap(Point { x: 1.0, y: 1.0 }));
        // Forty short lines with a tab in each: far more than the queue holds.
        let text: String = (0..40).map(|i| format!("row{i}\tvalue{i}\n")).collect();
        for piece in text_commands(&text) {
            q.push(piece);
        }
        let mut typed = String::new();
        while let Some(c) = q.pop() {
            match c {
                Command::Text(t) => typed.push_str(&t),
                Command::Key(KEY_ENTER) => typed.push('\n'),
                Command::Key(KEY_TAB) => typed.push('\t'),
                _ => {}
            }
        }
        assert_eq!(typed, text);
        // Only the tap made room.
        assert_eq!(q.take_dropped(), 1);
    }

    #[test]
    fn the_screen_size_comes_from_hidumpers_report() {
        let out = "-- ScreenInfo\nscreen[0]: id=0, powerstatus=POWER_STATUS_ON, backlight=128, screenType=EXTERNAL_TYPE, \
                   render size: 1316x2832, physical screen resolution: 1316x2832, isvirtual=false\n";
        assert_eq!(parse_screen_size(out), Some(Screen { width: 1316, height: 2832 }));
        let lowered = "physical screen resolution: 1260x2720\nrender size: 945x2040";
        assert_eq!(parse_screen_size(lowered), Some(Screen { width: 945, height: 2040 }));
        assert_eq!(
            parse_screen_size("activeMode: 1084x2412, refreshrate=120"),
            Some(Screen { width: 1084, height: 2412 })
        );
        assert_eq!(parse_screen_size("render size: 0x0"), None);
        assert_eq!(parse_screen_size("nothing here 1x2"), None);
        assert_eq!(parse_screen_size(""), None);
    }

    #[test]
    fn a_sideways_picture_turns_the_screen() {
        let portrait = Screen { width: 1316, height: 2832 };
        assert_eq!(portrait.oriented(None), portrait);
        assert_eq!(portrait.oriented(Some((720, 1548))), portrait);
        assert_eq!(portrait.oriented(Some((1548, 720))), Screen { width: 2832, height: 1316 });
        assert_eq!(portrait.oriented(Some((800, 800))), portrait);
    }

    #[test]
    fn outcomes_read_the_exit_code_hdc_doesnt_pass_back() {
        assert_eq!(outcome("nl-exit:0\n"), Outcome::Done);
        assert_eq!(outcome("\nsome output\nnl-exit:0\n\n"), Outcome::Done);
        assert_eq!(
            outcome("uinput: bad option\nnl-exit:1\n"),
            Outcome::Failed(1, "uinput: bad option".into())
        );
        assert_eq!(
            outcome("[Fail]Device not founded or connected\n"),
            Outcome::Unreachable("[Fail]Device not founded or connected".into())
        );
        assert_eq!(outcome(""), Outcome::Unreachable(String::new()));
        assert!(uitest_refused("Usage: uitest uiInput ..."));
        assert!(!uitest_refused("No Error"));
    }
}
