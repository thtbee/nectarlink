// SPDX-License-Identifier: GPL-3.0-or-later
//! What each click on the tray icon does (#914): left-click, double-click and
//! middle-click each run one [`TrayClickAction`], and a double-click never
//! runs the left-click's action as well.
//!
//! The tray reports clicks as the system gives them. Windows sends a click
//! and then a double-click for the same two presses (and may report the
//! second press as a click too); a Linux tray behind StatusNotifierItem only
//! reports clicks, so two quick ones are the double-click; the older XEmbed
//! tray sends a click and then a double-click. [`Dispatcher`] turns all of
//! these into actions. When a double-click does something else, one click
//! waits the system's double-click time before it runs, to see whether a
//! second follows. When it does the same thing, or nothing, one click runs
//! at once.

use std::time::{Duration, Instant};

use crate::settings::TrayClickAction;

/// A click on the tray icon, as the system reported it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    Left,
    Double,
    Middle,
}

/// What each click is set to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Actions {
    pub left: TrayClickAction,
    pub double: TrayClickAction,
    pub middle: TrayClickAction,
}

impl Actions {
    /// The user's choices in Settings.
    pub fn current() -> Self {
        Actions {
            left: crate::settings::tray_left_click(),
            double: crate::settings::tray_double_click(),
            middle: crate::settings::tray_middle_click(),
        }
    }

    /// What selecting the icon with the keyboard does: the left-click's
    /// action, or opening NectarLink when that's Nothing, so the icon always
    /// does something from the keyboard.
    pub fn keyboard(self) -> TrayClickAction {
        if self.left == TrayClickAction::None { TrayClickAction::Open } else { self.left }
    }

    /// Whether one click has to wait to see if it's the start of a double-click.
    fn waits(self) -> bool {
        self.double != TrayClickAction::None && self.double != self.left
    }
}

/// What to do after a click or a timer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Outcome {
    /// Actions to run now, in order. Never [`TrayClickAction::None`].
    pub run: Vec<TrayClickAction>,
    /// Call [`Dispatcher::timer`] again after this long.
    pub wait: Option<Duration>,
}

impl Outcome {
    fn push(&mut self, action: TrayClickAction) {
        if action != TrayClickAction::None {
            self.run.push(action);
        }
    }
}

/// Tells one click from two. Owned by the tray's thread.
#[derive(Debug, Default)]
pub struct Dispatcher {
    /// A click waiting to see if a second one follows.
    pending: Option<Instant>,
    /// The last click that ran at once while a double-click does the same thing.
    last_left: Option<Instant>,
    /// A double-click just ran: the system's late report of its second press
    /// is ignored until then.
    swallow_until: Option<Instant>,
}

impl Dispatcher {
    /// Handles a click. `interval` is the system's double-click time.
    pub fn click(&mut self, click: Click, actions: Actions, interval: Duration, now: Instant) -> Outcome {
        let mut out = self.expire(actions, interval, now);
        match click {
            Click::Middle => out.push(actions.middle),
            Click::Left => self.left(actions, interval, now, &mut out),
            Click::Double => self.double(actions, interval, now, &mut out),
        }
        out.wait = self.wait(interval, now);
        out
    }

    /// Runs a waiting click once the double-click time has passed with no
    /// second click.
    pub fn timer(&mut self, actions: Actions, interval: Duration, now: Instant) -> Outcome {
        let mut out = self.expire(actions, interval, now);
        out.wait = self.wait(interval, now);
        out
    }

    /// How long until a waiting click runs, if one is waiting.
    pub fn wait(&self, interval: Duration, now: Instant) -> Option<Duration> {
        self.pending.map(|at| interval.saturating_sub(now.saturating_duration_since(at)))
    }

    fn expire(&mut self, actions: Actions, interval: Duration, now: Instant) -> Outcome {
        let mut out = Outcome::default();
        if self.pending.is_some_and(|at| now.saturating_duration_since(at) >= interval) {
            self.pending = None;
            out.push(actions.left);
        }
        out
    }

    fn swallowed(&mut self, now: Instant) -> bool {
        self.swallow_until.take().is_some_and(|until| now < until)
    }

    fn left(&mut self, actions: Actions, interval: Duration, now: Instant, out: &mut Outcome) {
        if self.swallowed(now) {
            return;
        }
        if actions.double == TrayClickAction::None {
            out.push(actions.left);
        } else if !actions.waits() {
            // A double-click does what one click does: it does it once.
            if self.last_left.take().is_some_and(|at| now.saturating_duration_since(at) < interval) {
                return;
            }
            self.last_left = Some(now);
            out.push(actions.left);
        } else if self.pending.take().is_some() {
            // The second of two quick clicks, where the tray sends no double-click.
            self.swallow_until = Some(now + interval);
            out.push(actions.double);
        } else {
            self.pending = Some(now);
        }
    }

    fn double(&mut self, actions: Actions, interval: Duration, now: Instant, out: &mut Outcome) {
        if self.swallowed(now) {
            return;
        }
        if actions.double == TrayClickAction::None {
            return;
        }
        self.pending = None;
        self.last_left = None;
        self.swallow_until = Some(now + interval);
        if actions.waits() {
            out.push(actions.double);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::TrayClickAction as A;

    const T: Duration = Duration::from_millis(500);

    fn actions(left: A, double: A, middle: A) -> Actions {
        Actions { left, double, middle }
    }

    fn ms(start: Instant, n: u64) -> Instant {
        start + Duration::from_millis(n)
    }

    #[test]
    fn todays_defaults_open_at_once_and_once_on_a_double_click() {
        let a = actions(A::Open, A::Open, A::None);
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        // Windows: a click, the double-click, then the second press as a click.
        let first = d.click(Click::Left, a, T, t0);
        assert_eq!(first, Outcome { run: vec![A::Open], wait: None });
        assert_eq!(d.click(Click::Double, a, T, ms(t0, 200)), Outcome::default());
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 260)), Outcome::default());
        // A click well after is a click again.
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 2000)).run, vec![A::Open]);
        // A middle-click does nothing by default.
        assert_eq!(d.click(Click::Middle, a, T, ms(t0, 3000)), Outcome::default());
    }

    #[test]
    fn two_quick_clicks_on_a_tray_without_double_clicks_open_once() {
        let a = actions(A::Open, A::Open, A::None);
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        assert_eq!(d.click(Click::Left, a, T, t0).run, vec![A::Open]);
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 250)).run, Vec::<A>::new());
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 900)).run, vec![A::Open]);
    }

    #[test]
    fn one_click_waits_when_a_double_click_does_something_else() {
        let a = actions(A::Flyout, A::Open, A::None);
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
        let a = actions(A::Flyout, A::Mirror, A::None);
        let t0 = Instant::now();

        // Windows and XEmbed: a click, then the double-click, then maybe the second press as a click.
        let mut d = Dispatcher::default();
        assert!(d.click(Click::Left, a, T, t0).run.is_empty());
        assert_eq!(d.click(Click::Double, a, T, ms(t0, 180)).run, vec![A::Mirror]);
        assert!(d.click(Click::Left, a, T, ms(t0, 240)).run.is_empty());
        assert_eq!(d.timer(a, T, ms(t0, 800)), Outcome::default());

        // StatusNotifierItem: just two clicks.
        let mut d = Dispatcher::default();
        assert!(d.click(Click::Left, a, T, t0).run.is_empty());
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 200)).run, vec![A::Mirror]);
        assert_eq!(d.timer(a, T, ms(t0, 800)), Outcome::default());

        // A tray that reports the second press as a click and then as a double-click.
        let mut d = Dispatcher::default();
        assert!(d.click(Click::Left, a, T, t0).run.is_empty());
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 200)).run, vec![A::Mirror]);
        assert!(d.click(Click::Double, a, T, ms(t0, 201)).run.is_empty());
    }

    #[test]
    fn the_late_report_of_a_double_click_is_only_ignored_for_a_moment() {
        let a = actions(A::Flyout, A::Open, A::None);
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        d.click(Click::Left, a, T, t0);
        assert_eq!(d.click(Click::Double, a, T, ms(t0, 150)).run, vec![A::Open]);
        // A new click after the double-click time starts a new wait.
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 1000)), Outcome { run: vec![], wait: Some(T) });
        assert_eq!(d.timer(a, T, ms(t0, 1500)).run, vec![A::Flyout]);
    }

    #[test]
    fn a_click_whose_wait_ran_out_runs_before_the_next_one() {
        let a = actions(A::Shelf, A::SendFiles, A::None);
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        d.click(Click::Left, a, T, t0);
        // The timer was late: the first click runs, and the new one waits.
        let late = d.click(Click::Left, a, T, ms(t0, 700));
        assert_eq!(late, Outcome { run: vec![A::Shelf], wait: Some(T) });
        assert_eq!(d.timer(a, T, ms(t0, 1200)).run, vec![A::Shelf]);
    }

    #[test]
    fn with_nothing_on_a_double_click_every_click_runs_at_once() {
        let a = actions(A::Flyout, A::None, A::PlayPause);
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        assert_eq!(d.click(Click::Left, a, T, t0), Outcome { run: vec![A::Flyout], wait: None });
        assert_eq!(d.click(Click::Double, a, T, ms(t0, 150)), Outcome::default());
        assert_eq!(d.click(Click::Left, a, T, ms(t0, 200)).run, vec![A::Flyout]);
        assert_eq!(d.click(Click::Middle, a, T, ms(t0, 300)).run, vec![A::PlayPause]);
    }

    #[test]
    fn nothing_on_a_left_click_still_lets_a_double_click_run() {
        let a = actions(A::None, A::Open, A::Menu);
        let t0 = Instant::now();
        let mut d = Dispatcher::default();
        assert_eq!(d.click(Click::Left, a, T, t0), Outcome { run: vec![], wait: Some(T) });
        assert_eq!(d.timer(a, T, ms(t0, 500)), Outcome::default());
        d.click(Click::Left, a, T, ms(t0, 1000));
        assert_eq!(d.click(Click::Double, a, T, ms(t0, 1100)).run, vec![A::Open]);
        // The middle-click runs at once, waiting click or not.
        d.click(Click::Left, a, T, ms(t0, 3000));
        assert_eq!(
            d.click(Click::Middle, a, T, ms(t0, 3100)),
            Outcome { run: vec![A::Menu], wait: Some(T - Duration::from_millis(100)) }
        );
    }

    #[test]
    fn the_keyboard_always_does_something() {
        assert_eq!(actions(A::Flyout, A::Open, A::None).keyboard(), A::Flyout);
        assert_eq!(actions(A::None, A::Mirror, A::None).keyboard(), A::Open);
    }
}
