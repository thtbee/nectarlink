// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What each click on the tray icon does (#914): left-click, double-click,
//! middle-click and middle double-click each run one [`TrayClickAction`], and
//! a double-click never runs the single click's action as well.
//!
//! The tray reports clicks as the system gives them. Windows sends a click
//! and then a double-click for the same two presses (and may report the
//! second press as a click too); a Linux tray behind StatusNotifierItem (KDE
//! Plasma, GNOME with AppIndicator) only reports clicks, so two quick ones are
//! the double-click; the older XEmbed tray sends a click and then a
//! double-click. Only Windows reports a middle double-click, so two quick
//! middle-clicks are one everywhere. [`Dispatcher`] turns all of these into
//! actions, the same way for each button:
//!
//! - When the double-click does something else, one click waits the system's
//!   double-click time before it runs, to see whether a second follows.
//! - When it does the same thing, or nothing, one click runs at once and the
//!   second click of a double-click is ignored. A toggle (Show or hide window,
//!   Now playing, Play or pause) is never undone by the click that made it a
//!   double-click, whether or not the tray reports double-clicks.
//!
//! Windows 11's taskbar was seen running a middle double-click's single
//! action (#1157): its tray doesn't report every press of a quick pair of
//! middle-clicks. So after a middle-click that waits, the Windows trays also
//! look at the middle button themselves for the double-click time
//! ([`SecondPress`]), and a second press there, close to the first, is the
//! middle double-click. A double-click the tray reports with no left-click
//! before it, just after a middle-click, is taken as the middle one too. The
//! late reports of a double-click's second press are all ignored for the
//! double-click time after it ran, however many come.
//!
//! A dispatcher only holds the timing of the clicks it was given, so another
//! tray icon (#911) gets its own [`Dispatcher`] and its own [`Actions`]: the
//! media icon's are its own choices of the same [`TrayClickAction`]s (#1100),
//! [`Actions::media`].

use std::time::{Duration, Instant};

use crate::settings::TrayClickAction;

/// An action a click can be set to, one of which does nothing.
pub trait ClickAction: Copy + Eq {
    /// The action that does nothing: never run, and a double-click set to it
    /// never makes one click wait.
    const NONE: Self;
}

impl ClickAction for TrayClickAction {
    const NONE: Self = TrayClickAction::None;
}

/// A click on the tray icon, as the system reported it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    Left,
    Double,
    Middle,
    /// Only Windows reports one; elsewhere it's two quick middle-clicks.
    #[cfg_attr(not(windows), allow(dead_code))]
    MiddleDouble,
}

impl Click {
    /// The click's name in the log.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn name(self) -> &'static str {
        match self {
            Click::Left => "left",
            Click::Double => "double",
            Click::Middle => "middle",
            Click::MiddleDouble => "middle_double",
        }
    }
}

/// What one button's click and double-click are set to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pair<A> {
    pub single: A,
    pub double: A,
}

impl<A: ClickAction> Pair<A> {
    /// Whether one click has to wait to see if it's the start of a double-click.
    fn waits(self) -> bool {
        self.double != A::NONE && self.double != self.single
    }
}

/// What each click is set to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Actions<A = TrayClickAction> {
    pub left: Pair<A>,
    pub middle: Pair<A>,
}

impl Actions<TrayClickAction> {
    /// The user's choices in Settings.
    pub fn current() -> Self {
        Actions {
            left: Pair {
                single: crate::settings::tray_left_click(),
                double: crate::settings::tray_double_click(),
            },
            middle: Pair {
                single: crate::settings::tray_middle_click(),
                double: crate::settings::tray_middle_double_click(),
            },
        }
    }

    /// The user's choices in Settings for the media tray icon (#1100).
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn media() -> Self {
        Actions {
            left: Pair {
                single: crate::settings::media_tray_left_click(),
                double: crate::settings::media_tray_double_click(),
            },
            middle: Pair {
                single: crate::settings::media_tray_middle_click(),
                double: crate::settings::media_tray_middle_double_click(),
            },
        }
    }

    /// What selecting the icon with the keyboard does: the left-click's
    /// action, or opening NectarLink when that's Nothing, so the icon always
    /// does something from the keyboard. Only Windows tells a keyboard
    /// selection apart.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn keyboard(self) -> TrayClickAction {
        self.keyboard_or(TrayClickAction::Open)
    }

    /// [`Actions::keyboard`] with `fallback` for a left-click set to Nothing:
    /// the media icon plays or pauses.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn keyboard_or(self, fallback: TrayClickAction) -> TrayClickAction {
        if self.left.single == TrayClickAction::None { fallback } else { self.left.single }
    }
}

/// What to do after a click or a timer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome<A = TrayClickAction> {
    /// Actions to run now, in order. Never [`ClickAction::NONE`].
    pub run: Vec<A>,
    /// Call [`Dispatcher::timer`] again after this long.
    pub wait: Option<Duration>,
}

impl<A> Default for Outcome<A> {
    fn default() -> Self {
        Outcome { run: Vec::new(), wait: None }
    }
}

impl<A: ClickAction> Outcome<A> {
    fn push(&mut self, action: A) {
        if action != A::NONE {
            self.run.push(action);
        }
    }
}

/// One button's clicks.
#[derive(Debug, Default)]
struct Button {
    /// A click waiting to see if a second one follows.
    pending: Option<Instant>,
    /// The last click that ran at once, while a double-click does nothing else.
    last_single: Option<Instant>,
    /// A double-click just ran: the system's late reports of its second press
    /// are ignored until then.
    swallow_until: Option<Instant>,
    /// When the system last reported a click of this button, ignored or not.
    last_press: Option<Instant>,
}

impl Button {
    /// The waiting click, with when it came, once its double-click time is up.
    fn expire<A: ClickAction>(
        &mut self,
        pair: Pair<A>,
        interval: Duration,
        now: Instant,
    ) -> Option<(Instant, A)> {
        let at = self.pending.filter(|at| now.saturating_duration_since(*at) >= interval)?;
        self.pending = None;
        Some((at, pair.single))
    }

    fn wait(&self, interval: Duration, now: Instant) -> Option<Duration> {
        self.pending.map(|at| interval.saturating_sub(now.saturating_duration_since(at)))
    }

    /// Whether a report comes within the double-click time after a
    /// double-click ran: one of its second press, however many the system
    /// sends (the second press as a click, as a double-click, or both, and
    /// the press [`SecondPress`] saw).
    fn swallowed(&mut self, now: Instant) -> bool {
        if self.swallow_until.is_some_and(|until| now < until) {
            return true;
        }
        self.swallow_until = None;
        false
    }

    fn pressed_within(&self, interval: Duration, now: Instant) -> bool {
        self.last_press.is_some_and(|at| now.saturating_duration_since(at) < interval)
    }

    fn single<A: ClickAction>(
        &mut self,
        pair: Pair<A>,
        interval: Duration,
        now: Instant,
        out: &mut Outcome<A>,
    ) {
        self.last_press = Some(now);
        if self.swallowed(now) {
            return;
        }
        if !pair.waits() {
            // A double-click does nothing else: one click runs at once, and the
            // second click of a double-click doesn't run it again.
            if self.last_single.take().is_some_and(|at| now.saturating_duration_since(at) < interval) {
                return;
            }
            self.last_single = Some(now);
            out.push(pair.single);
        } else if self.pending.take().is_some() {
            // The second of two quick clicks, where the tray sends no double-click.
            self.swallow_until = Some(now + interval);
            out.push(pair.double);
        } else {
            self.pending = Some(now);
        }
    }

    fn double<A: ClickAction>(
        &mut self,
        pair: Pair<A>,
        interval: Duration,
        now: Instant,
        out: &mut Outcome<A>,
    ) {
        if self.swallowed(now) {
            return;
        }
        self.pending = None;
        self.last_single = None;
        self.swallow_until = Some(now + interval);
        // Otherwise the first click already ran, and that's the double-click's action.
        if pair.waits() {
            out.push(pair.double);
        }
    }
}

/// Tells one click from two, for each button. Owned by the tray's thread.
#[derive(Debug, Default)]
pub struct Dispatcher {
    left: Button,
    middle: Button,
    /// When the icon was last selected with the keyboard.
    last_key: Option<Instant>,
}

impl Dispatcher {
    /// Handles a click. `interval` is the system's double-click time.
    pub fn click<A: ClickAction>(
        &mut self,
        click: Click,
        actions: Actions<A>,
        interval: Duration,
        now: Instant,
    ) -> Outcome<A> {
        let mut out = self.expire(actions, interval, now);
        match click {
            Click::Left => self.left.single(actions.left, interval, now, &mut out),
            // A double-click with no left-click before it, just after a
            // middle-click: a tray that doesn't say which button's
            // double-click it is.
            Click::Double
                if !self.left.pressed_within(interval, now) && self.middle.pressed_within(interval, now) =>
            {
                self.middle.double(actions.middle, interval, now, &mut out)
            }
            Click::Double => self.left.double(actions.left, interval, now, &mut out),
            Click::Middle => self.middle.single(actions.middle, interval, now, &mut out),
            Click::MiddleDouble => self.middle.double(actions.middle, interval, now, &mut out),
        }
        out.wait = self.wait(interval, now);
        out
    }

    /// Handles selecting the icon with the keyboard: `action` runs at once,
    /// without waiting for a second. Windows is reported to send the selection
    /// twice for one press of Enter, so a second one within the double-click
    /// time is taken as the same press, and a toggle isn't undone by it.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn key<A: ClickAction>(&mut self, action: A, interval: Duration, now: Instant) -> Outcome<A> {
        // A waiting click keeps waiting: its timer still runs it.
        let mut out = Outcome::default();
        if !self.last_key.is_some_and(|at| now.saturating_duration_since(at) < interval) {
            out.push(action);
        }
        self.last_key = Some(now);
        out.wait = self.wait(interval, now);
        out
    }

    /// Runs a waiting click once the double-click time has passed with no
    /// second click.
    pub fn timer<A: ClickAction>(
        &mut self,
        actions: Actions<A>,
        interval: Duration,
        now: Instant,
    ) -> Outcome<A> {
        let mut out = self.expire(actions, interval, now);
        out.wait = self.wait(interval, now);
        out
    }

    /// Whether a middle-click waits to see if a second one follows, which the
    /// Windows trays then look for themselves ([`SecondPress`]).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn middle_waiting(&self) -> bool {
        self.middle.pending.is_some()
    }

    /// How long until the next waiting click runs, if one is waiting.
    pub fn wait(&self, interval: Duration, now: Instant) -> Option<Duration> {
        match (self.left.wait(interval, now), self.middle.wait(interval, now)) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// The waiting clicks whose time is up, in the order they came.
    fn expire<A: ClickAction>(
        &mut self,
        actions: Actions<A>,
        interval: Duration,
        now: Instant,
    ) -> Outcome<A> {
        let mut due: Vec<(Instant, A)> = [
            self.left.expire(actions.left, interval, now),
            self.middle.expire(actions.middle, interval, now),
        ]
        .into_iter()
        .flatten()
        .collect();
        due.sort_by_key(|(at, _)| *at);
        let mut out = Outcome::default();
        for (_, action) in due {
            out.push(action);
        }
        out
    }
}

/// The mouse's middle button and pointer, as one look at them saw them.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mouse {
    /// The button is down now.
    pub down: bool,
    /// The system saw it go down since the last look, even if it's up again.
    pub pressed: bool,
    /// The pointer, in screen pixels.
    pub at: (i32, i32),
}

/// What a look for a middle double-click's second press found.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The button went down again close to the first click: the double-click.
    Pressed,
    /// Nothing yet: look again.
    Waiting,
    /// The double-click time is up, or the second press was too far away:
    /// stop looking.
    Over,
}

/// Looks for the second press of a middle double-click the tray may not
/// report (#1157), from the first click until the double-click time is up,
/// the way the system tells a double-click: the button goes down again
/// within the double-click time and inside the double-click rectangle,
/// centred on where the first click was.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy)]
pub struct SecondPress {
    since: Instant,
    at: (i32, i32),
    was_down: bool,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl SecondPress {
    /// Starts looking as the first click is reported. A button still down
    /// then is the first press: only going down again counts. `mouse.pressed`
    /// is about the first press too, and is left out.
    pub fn start(mouse: Mouse, now: Instant) -> SecondPress {
        SecondPress { since: now, at: mouse.at, was_down: mouse.down }
    }

    /// One look. `slop` is the double-click rectangle's width and height.
    pub fn look(&mut self, mouse: Mouse, now: Instant, interval: Duration, slop: (i32, i32)) -> Look {
        if now.saturating_duration_since(self.since) >= interval {
            return Look::Over;
        }
        let went_down = (mouse.down && !self.was_down) || mouse.pressed;
        self.was_down = mouse.down;
        if !went_down {
            return Look::Waiting;
        }
        let near = |a: i32, b: i32, room: i32| a.abs_diff(b) <= room.max(0).unsigned_abs() / 2;
        if near(mouse.at.0, self.at.0, slop.0) && near(mouse.at.1, self.at.1, slop.1) {
            Look::Pressed
        } else {
            Look::Over
        }
    }
}

/// Writes a click on a tray icon to the detailed log: which icon
/// (`"main"` or `"media"`), which click (a [`Click::name`], `"key"`,
/// `"timer"` or `"second_press"`), what it ran and whether a click now
/// waits. Only the actions' names, nothing about what plays.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn log(icon: &'static str, click: &'static str, outcome: &Outcome) {
    let ran: Vec<&str> = outcome.run.iter().map(|a| a.key()).collect();
    let ran = if ran.is_empty() { "nothing".to_owned() } else { ran.join("+") };
    tracing::debug!(trigger = icon, kind = click, state = %ran, waits = outcome.wait.is_some(), "tray click");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::TrayClickAction as A;

    const T: Duration = Duration::from_millis(500);

    /// The left button set up, the middle doing nothing.
    fn actions(left: A, double: A) -> Actions {
        middle(left, double, A::None, A::None)
    }

    fn middle(left: A, double: A, middle: A, middle_double: A) -> Actions {
        Actions {
            left: Pair { single: left, double },
            middle: Pair { single: middle, double: middle_double },
        }
    }

    fn ms(start: Instant, n: u64) -> Instant {
        start + Duration::from_millis(n)
    }

    fn runs(actions: &[A]) -> Vec<A> {
        actions.to_vec()
    }

    #[test]
    fn todays_defaults_open_at_once_and_once_on_a_double_click() {
        let a = actions(A::Open, A::Open);
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        // Windows: a click, the double-click, then the second press as a click.
        let first = d.click(Click::Left, a, T, t0);
        assert_eq!(first, Outcome { run: vec![A::Open], wait: None });
        assert_eq!(d.click(Click::Double, a, T, ms(t0, 200)), Outcome::default());
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 260)), Outcome::default());
        // A click well after is a click again.
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 2000)).run, runs(&[A::Open]));
        // A middle-click does nothing by default.
        assert_eq!(d.click(Click::Middle, a, T, ms(t0, 3000)), Outcome::default());
    }

    #[test]
    fn two_quick_clicks_on_a_tray_without_double_clicks_open_once() {
        let a = actions(A::Open, A::Open);
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        assert_eq!(d.click(Click::Left, a, T, t0).run, runs(&[A::Open]));
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 250)).run, runs(&[]));
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 900)).run, runs(&[A::Open]));
    }

    #[test]
    fn panels_that_never_send_a_double_click_run_the_left_action_once() {
        // KDE Plasma and GNOME report each press of a double-click as a click.
        let t0 = Instant::now();
        for double in [A::None, A::ToggleWindow] {
            let a = actions(A::ToggleWindow, double);
            let mut d = Dispatcher::default();
            assert_eq!(d.click(Click::Left, a, T, t0), Outcome { run: vec![A::ToggleWindow], wait: None });
            assert_eq!(d.click(Click::Left, a, T, ms(t0, 220)), Outcome::default(), "{double:?}");
            // The next double-click toggles it back, once.
            assert_eq!(d.click(Click::Left, a, T, ms(t0, 1500)).run, runs(&[A::ToggleWindow]));
            assert_eq!(d.click(Click::Left, a, T, ms(t0, 1700)).run, runs(&[]), "{double:?}");
        }
        // With a double-click of its own, the left action doesn't run at all.
        let a = actions(A::ToggleWindow, A::PageMessages);
        let mut d = Dispatcher::default();
        assert!(d.click(Click::Left, a, T, t0).run.is_empty());
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 220)).run, runs(&[A::PageMessages]));
        assert_eq!(d.timer(a, T, ms(t0, 1000)), Outcome::default());
    }

    #[test]
    fn the_same_toggle_on_click_and_double_click_runs_once_on_windows() {
        // Windows: a click, the double-click, and the second press as a click, or not.
        let t0 = Instant::now();
        for double in [A::ToggleWindow, A::None] {
            let a = actions(A::ToggleWindow, double);
            let mut d = Dispatcher::default();
            assert_eq!(d.click(Click::Left, a, T, t0).run, runs(&[A::ToggleWindow]));
            assert_eq!(d.click(Click::Double, a, T, ms(t0, 190)), Outcome::default(), "{double:?}");
            assert_eq!(d.click(Click::Left, a, T, ms(t0, 250)), Outcome::default(), "{double:?}");

            let mut d = Dispatcher::default();
            assert_eq!(d.click(Click::Left, a, T, t0).run, runs(&[A::ToggleWindow]));
            assert_eq!(d.click(Click::Double, a, T, ms(t0, 190)), Outcome::default(), "{double:?}");
            // A click after the double-click time toggles again.
            assert_eq!(d.click(Click::Left, a, T, ms(t0, 800)).run, runs(&[A::ToggleWindow]));
        }
    }

    #[test]
    fn one_click_waits_when_a_double_click_does_something_else() {
        let a = actions(A::Flyout, A::Open);
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        let first = d.click(Click::Left, a, T, t0);
        assert_eq!(first, Outcome { run: vec![], wait: Some(T) });
        // Too early: still waiting, for the rest of the time.
        assert_eq!(
            d.timer(a, T, ms(t0, 300)),
            Outcome { run: vec![], wait: Some(Duration::from_millis(200)) }
        );
        assert_eq!(d.timer(a, T, ms(t0, 500)), Outcome { run: vec![A::Flyout], wait: None });
        // Nothing left to run.
        assert_eq!(d.timer(a, T, ms(t0, 900)), Outcome::default());
    }

    #[test]
    fn a_double_click_never_also_runs_the_single_click() {
        let a = actions(A::Flyout, A::Mirror);
        let t0 = Instant::now();

        // Windows and XEmbed: a click, then the double-click, then maybe the second press as a click.
        let mut d = Dispatcher::default();
        assert!(d.click(Click::Left, a, T, t0).run.is_empty());
        assert_eq!(d.click(Click::Double, a, T, ms(t0, 180)).run, runs(&[A::Mirror]));
        assert!(d.click(Click::Left, a, T, ms(t0, 240)).run.is_empty());
        assert_eq!(d.timer(a, T, ms(t0, 800)), Outcome::default());

        // StatusNotifierItem: just two clicks.
        let mut d = Dispatcher::default();
        assert!(d.click(Click::Left, a, T, t0).run.is_empty());
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 200)).run, runs(&[A::Mirror]));
        assert_eq!(d.timer(a, T, ms(t0, 800)), Outcome::default());

        // A tray that reports the second press as a click and then as a double-click.
        let mut d = Dispatcher::default();
        assert!(d.click(Click::Left, a, T, t0).run.is_empty());
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 200)).run, runs(&[A::Mirror]));
        assert!(d.click(Click::Double, a, T, ms(t0, 201)).run.is_empty());
    }

    #[test]
    fn the_late_report_of_a_double_click_is_only_ignored_for_a_moment() {
        let a = actions(A::Flyout, A::Open);
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        d.click(Click::Left, a, T, t0);
        assert_eq!(d.click(Click::Double, a, T, ms(t0, 150)).run, runs(&[A::Open]));
        // A new click after the double-click time starts a new wait.
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 1000)), Outcome { run: vec![], wait: Some(T) });
        assert_eq!(d.timer(a, T, ms(t0, 1500)).run, runs(&[A::Flyout]));
    }

    #[test]
    fn a_click_whose_wait_ran_out_runs_before_the_next_one() {
        let a = actions(A::Shelf, A::SendFiles);
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        d.click(Click::Left, a, T, t0);
        // The timer was late: the first click runs, and the new one waits.
        let late = d.click(Click::Left, a, T, ms(t0, 700));
        assert_eq!(late, Outcome { run: vec![A::Shelf], wait: Some(T) });
        assert_eq!(d.timer(a, T, ms(t0, 1200)).run, runs(&[A::Shelf]));
    }

    #[test]
    fn with_nothing_on_a_double_click_one_click_runs_at_once() {
        let a = middle(A::Flyout, A::None, A::PlayPause, A::None);
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        assert_eq!(d.click(Click::Left, a, T, t0), Outcome { run: vec![A::Flyout], wait: None });
        // The double-click and the second press it brings add nothing.
        assert_eq!(d.click(Click::Double, a, T, ms(t0, 150)), Outcome::default());
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 200)), Outcome::default());
        // The middle button is its own.
        assert_eq!(
            d.click(Click::Middle, a, T, ms(t0, 300)),
            Outcome { run: vec![A::PlayPause], wait: None }
        );
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 900)).run, runs(&[A::Flyout]));
    }

    #[test]
    fn nothing_on_a_left_click_still_lets_a_double_click_run() {
        let a = middle(A::None, A::Open, A::Menu, A::None);
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        assert_eq!(d.click(Click::Left, a, T, t0), Outcome { run: vec![], wait: Some(T) });
        assert_eq!(d.timer(a, T, ms(t0, 500)), Outcome::default());
        d.click(Click::Left, a, T, ms(t0, 1000));
        assert_eq!(d.click(Click::Double, a, T, ms(t0, 1100)).run, runs(&[A::Open]));
        // The middle-click runs at once, waiting click or not.
        d.click(Click::Left, a, T, ms(t0, 3000));
        assert_eq!(
            d.click(Click::Middle, a, T, ms(t0, 3100)),
            Outcome { run: vec![A::Menu], wait: Some(T - Duration::from_millis(100)) }
        );
    }

    #[test]
    fn a_middle_double_click_works_like_the_left_one() {
        let a = middle(A::Open, A::Open, A::PlayPause, A::Flyout);
        let t0 = Instant::now();

        // Every tray: two quick middle-clicks.
        let mut d = Dispatcher::default();
        assert_eq!(d.click(Click::Middle, a, T, t0), Outcome { run: vec![], wait: Some(T) });
        assert_eq!(d.click(Click::Middle, a, T, ms(t0, 210)).run, runs(&[A::Flyout]));
        assert_eq!(d.timer(a, T, ms(t0, 900)), Outcome::default());

        // Windows: a middle-click, the middle double-click, then the second press.
        let mut d = Dispatcher::default();
        assert!(d.click(Click::Middle, a, T, t0).run.is_empty());
        assert_eq!(d.click(Click::MiddleDouble, a, T, ms(t0, 200)).run, runs(&[A::Flyout]));
        assert!(d.click(Click::Middle, a, T, ms(t0, 260)).run.is_empty());

        // One middle-click plays or pauses once its wait is up.
        let mut d = Dispatcher::default();
        d.click(Click::Middle, a, T, t0);
        assert_eq!(d.timer(a, T, ms(t0, 500)).run, runs(&[A::PlayPause]));

        // Nothing on the middle double-click: one middle-click runs at once, and once.
        let a = middle(A::Open, A::Open, A::PlayPause, A::None);
        let mut d = Dispatcher::default();
        assert_eq!(d.click(Click::Middle, a, T, t0), Outcome { run: vec![A::PlayPause], wait: None });
        assert_eq!(d.click(Click::Middle, a, T, ms(t0, 200)), Outcome::default());
        assert_eq!(d.click(Click::MiddleDouble, a, T, ms(t0, 201)), Outcome::default());
    }

    #[test]
    fn the_buttons_wait_on_their_own() {
        let a = middle(A::Shelf, A::Open, A::PlayPause, A::Flyout);
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        d.click(Click::Left, a, T, t0);
        // A middle-click doesn't turn the waiting left-click into a double-click.
        assert_eq!(
            d.click(Click::Middle, a, T, ms(t0, 100)),
            Outcome { run: vec![], wait: Some(Duration::from_millis(400)) }
        );
        // The left-click's wait is up first; the middle one still waits.
        assert_eq!(
            d.timer(a, T, ms(t0, 500)),
            Outcome { run: vec![A::Shelf], wait: Some(Duration::from_millis(100)) }
        );
        assert_eq!(d.timer(a, T, ms(t0, 600)), Outcome { run: vec![A::PlayPause], wait: None });

        // A late timer runs both, in the order they were clicked.
        let mut d = Dispatcher::default();
        d.click(Click::Middle, a, T, t0);
        d.click(Click::Left, a, T, ms(t0, 50));
        assert_eq!(d.timer(a, T, ms(t0, 900)).run, runs(&[A::PlayPause, A::Shelf]));
    }

    #[test]
    fn the_keyboard_always_does_something() {
        assert_eq!(actions(A::Flyout, A::Open).keyboard(), A::Flyout);
        assert_eq!(actions(A::None, A::Mirror).keyboard(), A::Open);
        // The media icon plays or pauses instead.
        assert_eq!(actions(A::None, A::None).keyboard_or(A::PlayPause), A::PlayPause);
        assert_eq!(actions(A::PlayerApp, A::None).keyboard_or(A::PlayPause), A::PlayerApp);
    }

    #[test]
    fn one_press_of_enter_reported_twice_toggles_once() {
        let a = actions(A::ToggleWindow, A::None);
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        assert_eq!(d.key(a.keyboard(), T, t0), Outcome { run: vec![A::ToggleWindow], wait: None });
        assert_eq!(d.key(a.keyboard(), T, ms(t0, 5)), Outcome::default());
        assert_eq!(d.key(a.keyboard(), T, ms(t0, 1000)).run, runs(&[A::ToggleWindow]));
        // A click waiting for a second keeps waiting, for the rest of its time.
        let a = actions(A::Flyout, A::Open);
        let mut d = Dispatcher::default();
        d.click(Click::Left, a, T, t0);
        assert_eq!(
            d.key(a.keyboard(), T, ms(t0, 100)),
            Outcome { run: vec![A::Flyout], wait: Some(Duration::from_millis(400)) }
        );
        assert_eq!(d.timer(a, T, ms(t0, 500)).run, runs(&[A::Flyout]));
    }

    #[test]
    fn another_icon_can_bring_its_own_actions() {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum Media {
            Nothing,
            Next,
            Previous,
        }
        impl ClickAction for Media {
            const NONE: Self = Media::Nothing;
        }
        let a = Actions {
            left: Pair { single: Media::Next, double: Media::Previous },
            middle: Pair { single: Media::Nothing, double: Media::Nothing },
        };
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        assert!(d.click(Click::Left, a, T, t0).run.is_empty());
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 200)).run, vec![Media::Previous]);
        assert_eq!(d.click(Click::Middle, a, T, ms(t0, 900)), Outcome::default());
    }

    #[test]
    fn a_middle_double_click_the_tray_half_reports_still_runs_once() {
        // Windows 11 (#1157): only the first middle-click comes from the tray;
        // the tray's own look at the button reports the second press.
        let a = middle(A::Open, A::Open, A::Next, A::Previous);
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        assert_eq!(d.click(Click::Middle, a, T, t0), Outcome { run: vec![], wait: Some(T) });
        assert!(d.middle_waiting(), "the tray looks for the second press now");
        assert_eq!(d.click(Click::MiddleDouble, a, T, ms(t0, 180)).run, runs(&[A::Previous]));
        assert!(!d.middle_waiting());
        // The tray's late reports of that press, as a click and as a
        // double-click, all belong to it.
        assert_eq!(d.click(Click::MiddleDouble, a, T, ms(t0, 185)), Outcome::default());
        assert_eq!(d.click(Click::Middle, a, T, ms(t0, 260)), Outcome::default());
        assert_eq!(d.timer(a, T, ms(t0, 900)), Outcome::default(), "the single click never runs");
        // A middle-click after the double-click time waits again.
        assert_eq!(d.click(Click::Middle, a, T, ms(t0, 1500)), Outcome { run: vec![], wait: Some(T) });
        assert_eq!(d.timer(a, T, ms(t0, 2000)).run, runs(&[A::Next]));
    }

    #[test]
    fn every_late_report_of_a_double_clicks_second_press_is_ignored() {
        let a = actions(A::Flyout, A::Open);
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        d.click(Click::Left, a, T, t0);
        assert_eq!(d.click(Click::Double, a, T, ms(t0, 150)).run, runs(&[A::Open]));
        for at in [200, 210, 220] {
            assert_eq!(d.click(Click::Left, a, T, ms(t0, at)), Outcome::default(), "{at}");
        }
        assert_eq!(d.click(Click::Double, a, T, ms(t0, 230)), Outcome::default());
        assert_eq!(d.timer(a, T, ms(t0, 800)), Outcome::default());
        // Past the double-click time it's a new click.
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 900)), Outcome { run: vec![], wait: Some(T) });
    }

    #[test]
    fn a_double_click_with_no_left_click_before_it_is_the_middle_ones() {
        let a = middle(A::Shelf, A::Open, A::Next, A::Previous);
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        // A tray that reports the second middle press as a plain double-click.
        assert!(d.click(Click::Middle, a, T, t0).run.is_empty());
        assert_eq!(d.click(Click::Double, a, T, ms(t0, 200)).run, runs(&[A::Previous]));
        assert_eq!(d.timer(a, T, ms(t0, 900)), Outcome::default());
        // A left double-click is still the left one.
        assert!(d.click(Click::Left, a, T, ms(t0, 2000)).run.is_empty());
        assert_eq!(d.click(Click::Double, a, T, ms(t0, 2150)).run, runs(&[A::Open]));
        // Even right after a middle-click, which then runs on its own.
        assert!(d.click(Click::Middle, a, T, ms(t0, 4000)).run.is_empty());
        assert!(d.click(Click::Left, a, T, ms(t0, 4100)).run.is_empty());
        assert_eq!(d.click(Click::Double, a, T, ms(t0, 4200)).run, runs(&[A::Open]));
        assert_eq!(d.timer(a, T, ms(t0, 4600)).run, runs(&[A::Next]));
    }

    const SLOP: (i32, i32) = (4, 4);

    fn mouse(down: bool, pressed: bool, x: i32, y: i32) -> Mouse {
        Mouse { down, pressed, at: (x, y) }
    }

    #[test]
    fn the_second_press_is_the_button_going_down_again_where_the_first_was() {
        let t0 = Instant::now();
        let mut look = SecondPress::start(mouse(false, true, 100, 100), t0);
        // The first press's own "pressed since" is left out.
        assert_eq!(look.look(mouse(false, false, 100, 100), ms(t0, 10), T, SLOP), Look::Waiting);
        assert_eq!(look.look(mouse(true, false, 101, 98), ms(t0, 190), T, SLOP), Look::Pressed);

        // Too far from the first click: not a double-click.
        let mut look = SecondPress::start(mouse(false, false, 100, 100), t0);
        assert_eq!(look.look(mouse(true, false, 103, 100), ms(t0, 190), T, SLOP), Look::Over);

        // Nothing within the double-click time.
        let mut look = SecondPress::start(mouse(false, false, 100, 100), t0);
        assert_eq!(look.look(mouse(false, false, 100, 100), ms(t0, 499), T, SLOP), Look::Waiting);
        assert_eq!(look.look(mouse(true, false, 100, 100), ms(t0, 500), T, SLOP), Look::Over);
    }

    #[test]
    fn a_button_still_down_at_the_start_must_come_up_first() {
        let t0 = Instant::now();
        let mut look = SecondPress::start(mouse(true, false, 50, 50), t0);
        assert_eq!(look.look(mouse(true, false, 50, 50), ms(t0, 10), T, SLOP), Look::Waiting);
        assert_eq!(look.look(mouse(false, false, 50, 50), ms(t0, 60), T, SLOP), Look::Waiting);
        assert_eq!(look.look(mouse(true, false, 50, 51), ms(t0, 200), T, SLOP), Look::Pressed);
    }

    #[test]
    fn a_press_quicker_than_the_looks_still_counts() {
        // Down and up again between two looks: the system still says it went down.
        let t0 = Instant::now();
        let mut look = SecondPress::start(mouse(false, false, 10, 10), t0);
        assert_eq!(look.look(mouse(false, false, 10, 10), ms(t0, 10), T, SLOP), Look::Waiting);
        assert_eq!(look.look(mouse(false, true, 11, 10), ms(t0, 120), T, SLOP), Look::Pressed);
    }
}
