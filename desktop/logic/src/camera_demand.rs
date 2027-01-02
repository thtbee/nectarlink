// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! When the phone's camera starts and stops by itself because an app on the
//! PC opened or closed NectarLink Webcam (#1665).
//!
//! The camera says about once a second that an app takes frames from it
//! ([`CameraDemand::beat`]); in between, the app looks at the clock
//! ([`CameraDemand::tick`]). An app that ends without a word just stops, so
//! nothing here waits for a goodbye.
//!
//! The phone's microphone follows the same rules, with "an app records from it"
//! in place of the frames and a shorter wait (the app's `phone_mic::auto_start`).

use std::time::{Duration, Instant};

/// How long an app must keep the camera open before the phone's camera starts.
/// Listing the cameras takes no frames at all. A page that opens the camera to
/// ask for permission or read its name, and a settings page that's clicked
/// past, let go within a second or so, and would otherwise turn the phone's
/// camera on, or send it a request, for nothing.
///
/// In practice it's the second word from the camera that starts it, a second
/// after the first. A little less here, so that one that comes a moment early
/// counts too, and the wait doesn't become two seconds.
pub const START_AFTER: Duration = Duration::from_millis(900);

/// The same for the microphone. Apps that only ask for its name or for
/// permission stop recording as soon as it runs. A start for nothing costs
/// less than the camera's, and what's said at the start of a call is lost for
/// good. Sound has to be there all that time: [`CameraDemand::closed`].
pub const MIC_START_AFTER: Duration = Duration::from_millis(500);

/// Words from the camera that are further apart than this are two looks at it,
/// not one that lasts: nobody took frames in between.
const APART: Duration = Duration::from_millis(1500);

/// How long after the last frame an app counts as gone. The camera speaks up
/// once a second, so this is two missed in a row and some slack.
pub const GONE_AFTER: Duration = Duration::from_secs(3);

/// How long after the last frame the phone's camera stops. Going from a
/// call's lobby into the call, changing the resolution, or switching the
/// camera off and on in a call closes it for a few seconds and opens it again.
/// Stopping for each would leave the call without a picture while the phone
/// starts over, and ask for another tap on a phone that asks.
pub const STOP_AFTER: Duration = Duration::from_secs(10);

/// How often to look at the clock while something is going on.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// What the webcam is doing right now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Webcam {
    /// It streams, or the phone has been asked.
    pub running: bool,
    /// The switch is on and the phone to use is there and allows its camera.
    pub may_start: bool,
    /// Something in NectarLink still shows the picture (the camera window).
    pub watched: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Nothing,
    Start,
    /// Stop the webcam, or put away what's left of one that ended on its own.
    Stop,
}

/// Why the phone's camera doesn't start for an app that waits for it, in words for
/// the log. Nothing in them says which app or which phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhyNot {
    SwitchOff,
    OtherSource,
    NoPhone,
    ChosenPhoneAway,
    NotAllowed,
    BluetoothOnly,
    /// It was started, stopped or declined since the app opened the camera.
    Settled,
}

impl WhyNot {
    pub fn as_str(self) -> &'static str {
        match self {
            WhyNot::SwitchOff => "starting it by itself is off",
            WhyNot::OtherSource => "the webcam's source isn't the phone's camera",
            WhyNot::NoPhone => "no phone is connected",
            WhyNot::ChosenPhoneAway => "the chosen phone isn't connected",
            WhyNot::NotAllowed => "the phone's camera isn't allowed or available",
            WhyNot::BluetoothOnly => "the phone is connected over Bluetooth only",
            WhyNot::Settled => "it was already started, stopped or declined since the app opened the camera",
        }
    }
}

/// Whether Settings says to restart the PC in case Windows still runs the camera file from
/// before an update. `connected`: the running camera gives this app its frames, which an old
/// one does too. But one from before 0.1.8 never says that an app uses it, so with the camera
/// starting by itself (`auto_start`), only having `noticed` an app shows it's the new one.
pub fn may_be_old_camera(updated: bool, connected: bool, auto_start: bool, noticed: bool) -> bool {
    updated && (!connected || (auto_start && !noticed))
}

/// The webcam session started here, if any.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Ours {
    #[default]
    No,
    Running,
    /// It ended, or never came to be: stopped on the phone, or declined.
    Ended,
}

/// One use of the camera, from the first frame until nobody takes any.
#[derive(Debug, Clone, Copy)]
struct Opening {
    since: Instant,
    /// The camera was started for it, by us or by the user. It isn't started
    /// a second time until the camera is closed and opened again.
    settled: bool,
    /// Why the camera didn't start for it has been said.
    explained: bool,
}

#[derive(Debug)]
pub struct CameraDemand {
    start_after: Duration,
    opening: Option<Opening>,
    last_frame: Option<Instant>,
    ours: Ours,
}

impl Default for CameraDemand {
    fn default() -> Self {
        Self::new()
    }
}

impl CameraDemand {
    pub const fn new() -> Self {
        Self::after(START_AFTER)
    }

    /// For the phone's microphone.
    pub const fn for_microphone() -> Self {
        Self::after(MIC_START_AFTER)
    }

    const fn after(start_after: Duration) -> Self {
        Self { start_after, opening: None, last_frame: None, ours: Ours::No }
    }

    /// An app is taking frames.
    pub fn beat(&mut self, now: Instant, webcam: Webcam) -> Act {
        self.note(now, webcam);
        let apart = self.idle_for(now) >= APART;
        self.last_frame = Some(now);
        let start_after = self.start_after;
        let opening = self.opening.get_or_insert(Opening { since: now, settled: false, explained: false });
        if webcam.running {
            // Started by hand, or still on from a moment ago.
            opening.settled = true;
        }
        if apart && !opening.settled {
            opening.since = now;
        }
        if opening.settled || !webcam.may_start || now.saturating_duration_since(opening.since) < start_after
        {
            return Act::Nothing;
        }
        opening.settled = true;
        self.ours = Ours::Running;
        Act::Start
    }

    /// Time passed, or something changed, without a frame being taken.
    pub fn tick(&mut self, now: Instant, webcam: Webcam) -> Act {
        self.note(now, webcam);
        let idle = self.idle_for(now);
        let over = match self.ours {
            Ours::No => false,
            Ours::Running => idle >= STOP_AFTER && !webcam.watched,
            Ours::Ended => idle >= STOP_AFTER,
        };
        if !over {
            return Act::Nothing;
        }
        self.ours = Ours::No;
        Act::Stop
    }

    /// No app uses it any more, for certain (the sound system says so; the camera
    /// can't). One that only looked is over, and the next has to last by itself.
    pub fn closed(&mut self) {
        self.opening.take_if(|opening| !opening.settled);
    }

    /// The user started or stopped the webcam: it's theirs from here on, and
    /// stays as they left it for as long as the camera is open.
    pub fn by_hand(&mut self) {
        self.ours = Ours::No;
        if let Some(opening) = &mut self.opening {
            opening.settled = true;
        }
    }

    /// The connection to the phone went while its camera ran, or was asked for. One started here
    /// starts again once the phone is back, as long as the app still has the camera open: nobody
    /// stopped it.
    pub fn lost(&mut self) {
        if self.ours != Ours::Running {
            return;
        }
        self.ours = Ours::No;
        if let Some(opening) = &mut self.opening {
            opening.settled = false;
        }
    }

    /// Nobody will look any more. Whether a webcam started here still runs.
    pub fn end(&mut self) -> bool {
        let running = self.ours == Ours::Running;
        *self = Self::after(self.start_after);
        running
    }

    /// An app has the camera open and nobody has started the webcam for it.
    pub fn waiting(&self) -> bool {
        self.opening.is_some_and(|opening| !opening.settled)
    }

    /// Whether to say now why the app that has the camera open gets no picture from the
    /// phone: once each time it's opened, and not for a short look.
    pub fn explain(&mut self, webcam: Webcam) -> bool {
        let (Some(opening), Some(last)) = (&mut self.opening, self.last_frame) else { return false };
        let waits = !webcam.running && last.saturating_duration_since(opening.since) >= self.start_after;
        waits && !std::mem::replace(&mut opening.explained, true)
    }

    /// Whether a webcam started here is still to be stopped or put away.
    pub fn has_ours(&self) -> bool {
        self.ours != Ours::No
    }

    /// How long to sleep at most before the next [`Self::tick`]. `None`: until
    /// the camera is used. Sooner while an app waits: as soon as it has waited enough.
    pub fn look_in(&self, now: Instant) -> Option<Duration> {
        let enough = self
            .opening
            .filter(|opening| !opening.settled)
            .and_then(|opening| self.start_after.checked_sub(now.saturating_duration_since(opening.since)));
        let enough = enough.filter(|left| !left.is_zero());
        (self.opening.is_some() || self.has_ours())
            .then(|| enough.map_or(LOOK_EVERY, |left| left.min(LOOK_EVERY)))
    }

    fn idle_for(&self, now: Instant) -> Duration {
        self.last_frame.map_or(Duration::MAX, |last| now.saturating_duration_since(last))
    }

    /// Forgets an app that's gone, and follows what became of our webcam.
    fn note(&mut self, now: Instant, webcam: Webcam) {
        if self.idle_for(now) >= GONE_AFTER {
            self.opening = None;
        }
        self.ours = match (self.ours, webcam.running) {
            (Ours::Running, false) => Ours::Ended,
            // Ours ended, so this one was started by someone else.
            (Ours::Ended, true) => Ours::No,
            (ours, _) => ours,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const READY: Webcam = Webcam { running: false, may_start: true, watched: false };
    const ON: Webcam = Webcam { running: true, may_start: true, watched: false };
    const NOT_ALLOWED: Webcam = Webcam { running: false, may_start: false, watched: false };

    /// The demand on a clock that only the test moves, in milliseconds.
    struct Clock {
        demand: CameraDemand,
        start: Instant,
    }

    impl Clock {
        fn new() -> Self {
            Self { demand: CameraDemand::new(), start: Instant::now() }
        }
        fn beat(&mut self, ms: u64, webcam: Webcam) -> Act {
            self.demand.beat(self.start + Duration::from_millis(ms), webcam)
        }
        fn tick(&mut self, ms: u64, webcam: Webcam) -> Act {
            self.demand.tick(self.start + Duration::from_millis(ms), webcam)
        }
        fn look_in(&self, ms: u64) -> Option<Duration> {
            self.demand.look_in(self.start + Duration::from_millis(ms))
        }
        /// An app opens the camera at `ms` and it starts a second later.
        fn started_at(ms: u64) -> Self {
            let mut clock = Self::new();
            assert_eq!(clock.beat(ms, READY), Act::Nothing);
            assert_eq!(clock.beat(ms + 1000, READY), Act::Start);
            clock
        }
    }

    #[test]
    fn the_camera_starts_once_an_app_keeps_it_open() {
        let mut clock = Clock::started_at(0);
        assert_eq!(clock.beat(3000, ON), Act::Nothing);
        assert_eq!(clock.beat(4000, ON), Act::Nothing);
    }

    #[test]
    fn a_short_look_at_the_camera_starts_nothing() {
        let mut clock = Clock::new();
        assert_eq!(clock.beat(0, READY), Act::Nothing);
        for ms in (1000..30_000).step_by(1000) {
            assert_eq!(clock.tick(ms, READY), Act::Nothing);
        }
        assert_eq!(clock.look_in(30_000), None, "back to sleep");
        // The next look counts from its own start.
        assert_eq!(clock.beat(40_000, READY), Act::Nothing);
        assert_eq!(clock.beat(41_000, READY), Act::Start);
    }

    #[test]
    fn two_short_looks_arent_one_that_lasts() {
        let mut clock = Clock::new();
        assert_eq!(clock.beat(0, READY), Act::Nothing);
        assert_eq!(clock.beat(2000, READY), Act::Nothing);
        assert_eq!(clock.beat(4500, READY), Act::Nothing);
        assert_eq!(clock.beat(5500, READY), Act::Start, "this one lasts");
    }

    #[test]
    fn a_word_from_the_camera_that_comes_a_moment_early_counts() {
        let mut clock = Clock::new();
        assert_eq!(clock.beat(20, READY), Act::Nothing);
        assert_eq!(clock.beat(1000, READY), Act::Start);
    }

    #[test]
    fn the_microphone_starts_after_half_a_second_of_recording() {
        let mut clock = Clock::new();
        clock.demand = CameraDemand::for_microphone();
        assert_eq!(clock.beat(0, READY), Act::Nothing);
        assert_eq!(clock.look_in(0), Some(MIC_START_AFTER), "no later than it's due");
        assert_eq!(clock.beat(200, READY), Act::Nothing);
        assert_eq!(clock.look_in(200), Some(Duration::from_millis(300)));
        assert_eq!(clock.beat(500, READY), Act::Start);
        assert_eq!(clock.look_in(500), Some(LOOK_EVERY));
    }

    #[test]
    fn an_app_that_records_for_a_moment_again_and_again_starts_no_microphone() {
        let mut clock = Clock::new();
        clock.demand = CameraDemand::for_microphone();
        for ms in (0..5000).step_by(400) {
            assert_eq!(clock.beat(ms, READY), Act::Nothing);
            clock.demand.closed();
            assert_eq!(clock.tick(ms + 100, READY), Act::Nothing);
        }
        assert_eq!(clock.look_in(5000), None, "nobody waits");
        // One that runs already stays over a short break.
        assert_eq!(clock.beat(6000, READY), Act::Nothing);
        assert_eq!(clock.beat(6500, READY), Act::Start);
        clock.demand.closed();
        assert_eq!(clock.tick(7000, ON), Act::Nothing);
        assert_eq!(clock.beat(8000, ON), Act::Nothing);
        assert_eq!(clock.tick(18_000, ON), Act::Stop);
    }

    #[test]
    fn a_camera_thats_due_isnt_looked_at_without_a_rest() {
        let mut clock = Clock::new();
        clock.beat(0, READY);
        assert_eq!(clock.look_in(0), Some(START_AFTER));
        // Due, but the camera hasn't spoken up again yet.
        assert_eq!(clock.look_in(900), Some(LOOK_EVERY));
        assert_eq!(clock.look_in(950), Some(LOOK_EVERY));
    }

    #[test]
    fn it_stops_a_little_after_the_last_app_closes_it() {
        let mut clock = Clock::started_at(0);
        clock.beat(3000, ON);
        assert_eq!(clock.tick(3000 + 9_999, ON), Act::Nothing);
        assert!(clock.look_in(12_999).is_some());
        assert_eq!(clock.tick(3000 + 10_000, ON), Act::Stop);
        assert_eq!(clock.look_in(13_000), None);
        assert_eq!(clock.tick(20_000, READY), Act::Nothing);
    }

    #[test]
    fn from_the_lobby_into_the_call_the_camera_stays_on() {
        let mut clock = Clock::started_at(0);
        clock.beat(3000, ON);
        for ms in (4000..10_000).step_by(1000) {
            assert_eq!(clock.tick(ms, ON), Act::Nothing);
        }
        assert_eq!(clock.beat(10_000, ON), Act::Nothing);
        assert_eq!(clock.tick(13_500, ON), Act::Nothing, "the wait starts over");
        // Still the one started here: it stops when the call ends.
        assert_eq!(clock.tick(20_000, ON), Act::Stop);
    }

    #[test]
    fn with_the_switch_off_or_the_camera_not_allowed_nothing_starts() {
        let mut clock = Clock::new();
        for ms in (0..60_000).step_by(1000) {
            assert_eq!(clock.beat(ms, NOT_ALLOWED), Act::Nothing);
        }
        // The phone connects while the app still waits for a picture.
        assert_eq!(clock.beat(60_000, READY), Act::Start);
    }

    #[test]
    fn a_camera_the_user_started_is_never_stopped() {
        // Before the app opened it.
        let mut clock = Clock::new();
        for ms in (0..5000).step_by(1000) {
            assert_eq!(clock.beat(ms, ON), Act::Nothing);
        }
        assert_eq!(clock.tick(60_000, ON), Act::Nothing);

        // While the app was waiting.
        let mut clock = Clock::new();
        clock.beat(0, READY);
        clock.demand.by_hand();
        assert_eq!(clock.beat(1000, ON), Act::Nothing);
        assert_eq!(clock.beat(2000, ON), Act::Nothing);
        assert_eq!(clock.tick(60_000, ON), Act::Nothing);

        // Over one that started by itself: from another phone, say.
        let mut clock = Clock::started_at(0);
        clock.demand.by_hand();
        assert_eq!(clock.beat(3000, ON), Act::Nothing);
        assert_eq!(clock.tick(60_000, ON), Act::Nothing);
    }

    #[test]
    fn a_camera_the_user_stopped_waits_for_the_app_to_open_it_again() {
        let mut clock = Clock::started_at(0);
        clock.beat(3000, ON);
        clock.demand.by_hand();
        for ms in (4000..60_000).step_by(1000) {
            assert_eq!(clock.beat(ms, READY), Act::Nothing);
        }
        // Closed, then opened anew.
        assert_eq!(clock.tick(63_000, READY), Act::Nothing);
        assert_eq!(clock.beat(64_000, READY), Act::Nothing);
        assert_eq!(clock.beat(65_000, READY), Act::Start);
    }

    #[test]
    fn a_no_on_the_phone_isnt_asked_again_while_the_app_stays_open() {
        let mut clock = Clock::started_at(0);
        // Declined, timed out or stopped on the phone.
        for ms in (3000..200_000).step_by(1000) {
            assert_eq!(clock.beat(ms, READY), Act::Nothing);
        }
        // Once the app is gone, what the attempt left behind is put away, once.
        assert_eq!(clock.tick(205_000, READY), Act::Nothing);
        assert_eq!(clock.tick(209_000, READY), Act::Stop);
        assert_eq!(clock.tick(210_000, READY), Act::Nothing);
    }

    #[test]
    fn a_camera_lost_with_its_connection_starts_again_in_the_same_call() {
        let mut clock = Clock::started_at(0);
        clock.beat(3000, ON);
        clock.demand.lost();
        // The phone isn't back yet.
        for ms in (4000..9000).step_by(1000) {
            assert_eq!(clock.beat(ms, NOT_ALLOWED), Act::Nothing);
        }
        assert_eq!(clock.beat(9000, READY), Act::Start);
        // Still the one started here: it stops when the call ends.
        clock.beat(10_000, ON);
        assert_eq!(clock.tick(20_000, ON), Act::Stop);

        // The call ended while the phone was away: nothing starts, and nothing is left to stop.
        let mut clock = Clock::started_at(0);
        clock.beat(3000, ON);
        clock.demand.lost();
        assert_eq!(clock.tick(8000, READY), Act::Nothing);
        assert_eq!(clock.tick(30_000, READY), Act::Nothing);
        assert_eq!(clock.look_in(30_000), None, "back to sleep");
    }

    #[test]
    fn a_lost_connection_brings_back_nothing_the_user_started_or_stopped() {
        // Theirs.
        let mut clock = Clock::new();
        clock.beat(0, ON);
        clock.demand.lost();
        assert_eq!(clock.beat(5000, READY), Act::Nothing);
        // Declined, and the phone goes away after that.
        let mut clock = Clock::started_at(0);
        clock.beat(3000, READY);
        clock.demand.lost();
        assert_eq!(clock.beat(9000, READY), Act::Nothing);
    }

    #[test]
    fn a_camera_started_again_on_the_phone_is_the_users() {
        let mut clock = Clock::started_at(0);
        assert_eq!(clock.beat(3000, READY), Act::Nothing);
        assert_eq!(clock.beat(4000, ON), Act::Nothing);
        assert_eq!(clock.tick(60_000, ON), Act::Nothing);
    }

    #[test]
    fn the_camera_window_keeps_the_picture_until_it_closes() {
        let mut clock = Clock::started_at(0);
        let watched = Webcam { watched: true, ..ON };
        clock.beat(3000, watched);
        assert_eq!(clock.tick(60_000, watched), Act::Nothing);
        assert_eq!(clock.tick(61_000, ON), Act::Stop);
    }

    #[test]
    fn turning_the_switch_off_in_a_call_leaves_the_camera_on_until_it_ends() {
        let mut clock = Clock::started_at(0);
        let off = Webcam { may_start: false, ..ON };
        assert_eq!(clock.beat(3000, off), Act::Nothing);
        assert!(clock.demand.has_ours());
        assert_eq!(clock.tick(13_000, off), Act::Stop);
        assert!(!clock.demand.has_ours());
    }

    #[test]
    fn ending_the_watch_says_whether_a_camera_is_left_to_stop() {
        assert!(!Clock::new().demand.end());
        let mut clock = Clock::started_at(0);
        assert!(clock.demand.end());
        assert!(!clock.demand.end());
        let mut clock = Clock::started_at(0);
        clock.demand.by_hand();
        assert!(!clock.demand.end());
    }

    #[test]
    fn why_nothing_starts_is_said_once_for_each_opening() {
        let mut clock = Clock::new();
        let explain = |clock: &mut Clock, ms: u64, webcam| {
            clock.beat(ms, webcam);
            clock.demand.explain(webcam)
        };
        assert!(!explain(&mut clock, 0, NOT_ALLOWED), "maybe only a short look");
        clock.tick(3500, NOT_ALLOWED);
        assert!(!clock.demand.explain(NOT_ALLOWED), "it was one");
        clock.tick(4000, NOT_ALLOWED);
        explain(&mut clock, 10_000, NOT_ALLOWED);
        assert!(explain(&mut clock, 11_000, NOT_ALLOWED));
        for ms in (12_000..20_000).step_by(1000) {
            assert!(!explain(&mut clock, ms, NOT_ALLOWED));
        }
        // Closed, and opened again.
        clock.tick(30_000, NOT_ALLOWED);
        assert!(!clock.demand.explain(NOT_ALLOWED));
        assert!(!explain(&mut clock, 40_000, NOT_ALLOWED));
        assert!(explain(&mut clock, 41_000, NOT_ALLOWED));

        // Nothing to say while the camera is on; declined, it says that.
        let mut clock = Clock::started_at(0);
        assert!(!explain(&mut clock, 3000, ON));
        assert!(explain(&mut clock, 4000, READY));
        assert!(!clock.demand.waiting(), "settled");
    }

    #[test]
    fn an_old_camera_is_suspected_until_the_new_one_is_noticed() {
        // It gives this app its frames as the new one does, but nothing starts by itself.
        assert!(may_be_old_camera(true, true, true, false));
        assert!(!may_be_old_camera(true, true, true, true), "an app was noticed");
        assert!(!may_be_old_camera(true, true, false, false), "and works for starting by hand");
        assert!(may_be_old_camera(true, false, false, false));
        assert!(!may_be_old_camera(false, false, true, false), "never updated since the PC started");
    }

    #[test]
    fn it_waits_only_while_nobody_started_the_webcam() {
        let mut clock = Clock::new();
        assert!(!clock.demand.waiting());
        clock.beat(0, READY);
        assert!(clock.demand.waiting());
        clock.beat(1000, READY);
        assert!(!clock.demand.waiting());
    }
}
