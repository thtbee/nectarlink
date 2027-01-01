// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What took the time when the main window was slow to open (#1923): the steps
//! of the start and of the opening, by name, on the thread that draws the
//! windows. Each is two looks at the clock. What took a quarter of a second or
//! more by itself is kept, and the log names it after an opening of
//! [`LONG_OPENING_MS`] or more (`nectarlink_note_main_open` in `main.rs`).
//!
//! The names are fixed texts of the code's, never anything of the user's.

use std::{
    cell::RefCell,
    ffi::{CStr, c_char},
    marker::PhantomData,
    sync::{
        Mutex,
        atomic::{AtomicI32, Ordering},
    },
    time::{Duration, Instant},
};

/// An opening that took this long says which steps took it.
pub const LONG_OPENING_MS: i64 = 5_000;
/// A step shorter than this isn't worth a word.
const WORTH_NAMING: Duration = Duration::from_millis(250);

thread_local! {
    static STEPS: RefCell<Steps> = const { RefCell::new(Steps::new()) };
}
/// The step that runs now, for the thread that looks after this one.
static NOW: Mutex<&'static str> = Mutex::new("");
/// How many fonts are installed, once they were counted.
static FONTS: AtomicI32 = AtomicI32::new(0);

struct Open {
    name: &'static str,
    began: Instant,
    /// What the steps inside it took.
    inside: Duration,
}

struct Steps {
    open: Vec<Open>,
    long: Vec<(&'static str, Duration)>,
}

impl Steps {
    const fn new() -> Self {
        Self { open: Vec::new(), long: Vec::new() }
    }

    fn begin(&mut self, name: &'static str, now: Instant) {
        self.open.push(Open { name, began: now, inside: Duration::ZERO });
    }

    /// Ends the newest step called `name`, and those inside it that nobody
    /// ended. Nothing when there's none.
    fn end(&mut self, name: &'static str, now: Instant) {
        let Some(at) = self.open.iter().rposition(|step| step.name == name) else { return };
        while self.open.len() > at {
            let Some(step) = self.open.pop() else { return };
            let took = now.saturating_duration_since(step.began);
            if let Some(around) = self.open.last_mut() {
                around.inside += took;
            }
            let own = took.saturating_sub(step.inside);
            if own >= WORTH_NAMING {
                match self.long.iter_mut().find(|(name, _)| *name == step.name) {
                    Some((_, sum)) => *sum += own,
                    None => self.long.push((step.name, own)),
                }
            }
        }
    }

    fn current(&self) -> &'static str {
        self.open.last().map_or("", |step| step.name)
    }

    /// The steps worth naming, the longest first, and what of `whole` is left.
    fn text(&self, whole: Duration) -> String {
        let mut long = self.long.clone();
        long.sort_by_key(|(_, took)| std::cmp::Reverse(*took));
        let named: Duration = long.iter().map(|(_, took)| *took).sum();
        long.push(("the rest", whole.saturating_sub(named)));
        let parts: Vec<String> =
            long.iter().map(|(name, took)| format!("{name} {}", took.as_millis())).collect();
        parts.join(", ")
    }
}

fn with(change: impl FnOnce(&mut Steps)) {
    let now = STEPS.with_borrow_mut(|steps| {
        change(steps);
        steps.current()
    });
    *NOW.lock().unwrap_or_else(|e| e.into_inner()) = now;
}

/// A step that ends when this is dropped, on the thread it began on.
#[must_use]
#[derive(Debug)]
pub struct Step {
    name: &'static str,
    this_thread: PhantomData<*const ()>,
}

impl Drop for Step {
    fn drop(&mut self) {
        with(|steps| steps.end(self.name, Instant::now()));
    }
}

/// Begins a step. One that begins inside another isn't counted for both.
pub fn step(name: &'static str) -> Step {
    with(|steps| steps.begin(name, Instant::now()));
    Step { name, this_thread: PhantomData }
}

/// Steps that follow each other, as in `main`.
#[derive(Debug)]
pub struct InTurn(Option<Step>);

impl InTurn {
    pub fn begin(name: &'static str) -> Self {
        Self(Some(step(name)))
    }

    pub fn next(&mut self, name: &'static str) {
        // The one before ends first.
        self.0 = None;
        self.0 = Some(step(name));
    }
}

/// The main window's QML: from when it's asked for until it's to be shown.
const MAIN_WINDOW: &str = "main window";

/// The main window was asked for. What came before counts only if the start
/// itself opens it (`cold`).
pub fn main_window_asked(cold: bool) {
    with(|steps| {
        if !cold {
            *steps = Steps::new();
        }
        steps.begin(MAIN_WINDOW, Instant::now());
    });
}

/// It's built (`cpp/native_window.cpp`).
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn nectarlink_main_window_built() {
    with(|steps| steps.end(MAIN_WINDOW, Instant::now()));
}

/// `name` as the code's own text, if it's one.
///
/// # Safety
/// `name` is null or a string literal of the app's own code.
#[allow(unsafe_code)]
unsafe fn literal(name: *const c_char) -> Option<&'static str> {
    if name.is_null() {
        return None;
    }
    // SAFETY: as the caller promises: it ends in a NUL and is always there.
    let text: &'static CStr = unsafe { CStr::from_ptr(name) };
    text.to_str().ok()
}

/// Begins a step from C++.
///
/// # Safety
/// `name` is a string literal.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nectarlink_step_begin(name: *const c_char) {
    // SAFETY: as the caller promises.
    if let Some(name) = unsafe { literal(name) } {
        with(|steps| steps.begin(name, Instant::now()));
    }
}

/// Ends the step of that name, begun on this thread.
///
/// # Safety
/// `name` is a string literal.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nectarlink_step_end(name: *const c_char) {
    // SAFETY: as the caller promises.
    if let Some(name) = unsafe { literal(name) } {
        with(|steps| steps.end(name, Instant::now()));
    }
}

/// Which steps an opening of `whole_ms` took, when that was long.
pub fn of_long_opening(whole_ms: i64) -> Option<String> {
    let whole = Duration::from_millis(u64::try_from(whole_ms).ok().filter(|_| whole_ms >= LONG_OPENING_MS)?);
    Some(STEPS.with_borrow(|steps| steps.text(whole)))
}

pub fn set_fonts(count: i32) {
    FONTS.store(count, Ordering::Relaxed);
}

pub fn fonts() -> i32 {
    FONTS.load(Ordering::Relaxed)
}

/// The step the windows' thread is at, for any thread. Empty between steps.
#[cfg(windows)]
pub fn current() -> &'static str {
    NOW.try_lock().map_or("", |now| *now)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_step_counts_without_those_inside_it() {
        let t = Instant::now();
        let mut steps = Steps::new();
        steps.begin("QML", t);
        steps.begin("Preferences", t + ms(100));
        assert_eq!(steps.current(), "Preferences");
        steps.end("Preferences", t + ms(3_100));
        steps.begin("Deck", t + ms(3_100));
        steps.end("Deck", t + ms(3_200));
        assert_eq!(steps.current(), "QML");
        steps.end("QML", t + ms(4_200));
        assert_eq!(steps.current(), "");
        // Deck is too short to name, and QML's own are 4200 - 3000 - 100.
        assert_eq!(steps.text(ms(6_000)), "Preferences 3000, QML 1100, the rest 1900");
    }

    #[test]
    fn one_nobody_ended_goes_with_the_one_around_it() {
        let t = Instant::now();
        let mut steps = Steps::new();
        steps.begin("QML", t);
        steps.begin("main window", t + ms(500));
        steps.end("QML", t + ms(2_500));
        assert_eq!(steps.text(ms(2_500)), "main window 2000, QML 500, the rest 0");
        steps.end("main window", t + ms(9_000));
        assert!(steps.open.is_empty());
        assert_eq!(steps.long.len(), 2);
    }

    #[test]
    fn the_same_step_twice_is_named_once() {
        let t = Instant::now();
        let mut steps = Steps::new();
        for start in [0, 1_000] {
            steps.begin("fonts", t + ms(start));
            steps.end("fonts", t + ms(start + 400));
        }
        assert_eq!(steps.text(ms(5_000)), "fonts 800, the rest 4200");
    }

    #[test]
    fn only_a_long_opening_says_what_took_it() {
        main_window_asked(false);
        nectarlink_main_window_built();
        assert_eq!(of_long_opening(1_192), None);
        assert_eq!(of_long_opening(-1), None);
        assert_eq!(of_long_opening(27_033).as_deref(), Some("the rest 27033"));
    }

    /// The log hides the text of fields it doesn't know.
    #[test]
    fn the_log_shows_the_steps() {
        assert!(nectarlink_core::diag::layer::SAFE_FIELDS.contains(&"parts"));
        let text = "main window 2000, Preferences 800, the rest 0";
        assert_eq!(nectarlink_core::diag::redact::text(text), text);
    }

    #[test]
    fn each_object_qml_gets_from_the_bridge_is_a_step() {
        let bridge = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bridge");
        let mut seen = 0;
        for entry in std::fs::read_dir(bridge).unwrap().flatten() {
            let Ok(source) = std::fs::read_to_string(entry.path()) else { continue };
            // Only the code: some tests have the line in a text.
            for (at, line) in source.match_indices("\nimpl cxx_qt::Initialize for qobject::") {
                let name = source[at + line.len()..].split([' ', '{']).next().unwrap();
                let body: String = source[at + 1..].lines().take(6).collect();
                assert!(body.contains(&format!("open_steps::step(\"{name}\")")), "{name}: {body}");
                seen += 1;
            }
        }
        assert!(seen > 40, "{seen}");
    }
}
