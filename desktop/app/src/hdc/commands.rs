// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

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
    pub(super) fn kind(&self) -> &'static str {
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

    pub(super) fn px(self, p: Point) -> (u32, u32) {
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
pub(super) const SCROLL_MS: u32 = 250;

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
pub(super) const SCREEN_QUERY: &str = "hidumper -s RenderService -a screen";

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
pub(super) fn marked(line: &str) -> String {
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
pub(super) fn uitest_refused(output: &str) -> bool {
    let lower = output.to_ascii_lowercase();
    ["usage", "invalid", "not support", "unknown", "illegal"].iter().any(|w| lower.contains(w))
}
