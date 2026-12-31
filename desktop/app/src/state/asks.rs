// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What paired devices ask this PC's user: to control it, to view its screen or
//! webcam, to play its sound. One question shows at a time and the first one
//! stays: later ones wait their turn. Each has a time limit, an answer counts
//! only for the question it was given to, and after a no the device that asked
//! is quiet for a while.

use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, MirrorStart};

/// How long a question stays open. The device asking gives up about then.
pub const OPEN_FOR: Duration = Duration::from_secs(60);
/// A question that waited longer than this isn't shown any more.
const WAITS_AT_MOST: Duration = Duration::from_secs(40);
/// How long a device's questions are dropped after a no, or after nobody answered.
pub const QUIET_FOR: Duration = Duration::from_secs(60);
/// Questions kept at most, the open one included.
const MAX_ASKS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskKind {
    /// Use this PC's mouse and keyboard.
    Control,
    /// View this PC's screen, or a window on it.
    Screen,
    /// View this PC's webcam.
    Webcam,
    /// Play this PC's sound.
    Sound,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    /// Differs for every question.
    pub id: u32,
    pub device: DeviceId,
    pub kind: AskKind,
    /// What a device wants to view, for [`AskKind::Screen`] and [`AskKind::Webcam`].
    pub options: Option<MirrorStart>,
    asked: Instant,
    /// When it came up, once it did.
    shown: Option<Instant>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Asks {
    last_id: u32,
    /// The open question first, then those that wait.
    asks: VecDeque<Ask>,
    quiet: HashMap<DeviceId, Instant>,
    /// When a device last took a question back itself.
    taken_back: HashMap<DeviceId, Instant>,
    /// See [`Asks::take_unanswered_control`].
    unanswered_control: HashMap<DeviceId, bool>,
}

impl Asks {
    /// The question to show now.
    pub fn open(&self) -> Option<&Ask> {
        self.asks.front()
    }

    /// The devices whose question to control this PC went with no answer since the last
    /// call, and whether it was on screen. The core asks that question once: it has to hear
    /// that it may ask again.
    pub fn take_unanswered_control(&mut self) -> HashMap<DeviceId, bool> {
        std::mem::take(&mut self.unanswered_control)
    }

    /// Whether [`Self::take_unanswered_control`] has something.
    pub fn has_unanswered_control(&self) -> bool {
        !self.unanswered_control.is_empty()
    }

    /// Whether `device`'s question about `kind` is up, or waits its turn.
    pub fn waits(&self, device: DeviceId, kind: AskKind) -> bool {
        self.asks.iter().any(|a| a.device == device && a.kind == kind)
    }

    /// Takes in a question. False when it changes nothing: the device is quiet,
    /// it asks this already, or too much waits.
    pub fn add(
        &mut self,
        device: DeviceId,
        kind: AskKind,
        options: Option<MirrorStart>,
        now: Instant,
    ) -> bool {
        let expired = self.expire(now);
        if let Some(ask) = self.asks.iter_mut().find(|a| a.device == device && a.kind == kind) {
            // What was shown is what's allowed. Only the number is the newest: that one waits now.
            if let (Some(asked), Some(options)) = (&mut ask.options, options) {
                asked.run = options.run;
            }
            return expired;
        }
        if self.quiet.contains_key(&device) || self.asks.len() >= MAX_ASKS {
            self.went_unanswered(device, kind, false);
            return expired;
        }
        // Never 0, which QML reads as "none"; fits its int.
        self.last_id = self.last_id % 0x3FFF_FFFF + 1;
        self.asks.push_back(Ask { id: self.last_id, device, kind, options, asked: now, shown: None });
        self.show_next(now);
        true
    }

    /// The answer to the open question, if that's still `device`'s about
    /// `kind`: takes and returns it. Any other answer changes nothing.
    pub fn answer(&mut self, device: DeviceId, kind: AskKind, yes: bool, now: Instant) -> Option<Ask> {
        let ask = self.asks.pop_front_if(|a| a.device == device && a.kind == kind)?;
        if yes {
            self.quiet.remove(&device);
        } else {
            self.hush(device, now);
        }
        self.show_next(now);
        Some(ask)
    }

    /// Takes away what `device` asks (about `kind`, or everything): it's gone, or
    /// the user allowed it in Settings.
    pub fn withdraw(&mut self, device: DeviceId, kind: Option<AskKind>, now: Instant) -> bool {
        let before = self.asks.len();
        self.asks.retain(|a| a.device != device || kind.is_some_and(|k| a.kind != k));
        self.show_next(now);
        self.asks.len() != before
    }

    /// Takes away what `device` asks to see of this PC with a number up to `run`, or without one. What
    /// it has asked for since stays.
    pub fn withdraw_up_to(&mut self, device: DeviceId, run: u64, now: Instant) -> bool {
        let before = self.asks.len();
        self.asks.retain(|a| {
            let number = a.options.as_ref().and_then(|options| options.run);
            a.device != device
                || !matches!(a.kind, AskKind::Screen | AskKind::Webcam)
                || number.is_some_and(|number| number > run)
        });
        self.show_next(now);
        self.asks.len() != before
    }

    /// `device` took its question about `kind` back before an answer. Once in a while
    /// that's somebody who changed their mind; the second time it's quiet as after a no,
    /// or it could bring the window up here over and over.
    pub fn gave_up(&mut self, device: DeviceId, kind: AskKind, now: Instant) -> bool {
        if !self.withdraw(device, Some(kind), now) {
            return false;
        }
        self.taken_back.retain(|_, at| now.duration_since(*at) < QUIET_FOR);
        if self.taken_back.insert(device, now).is_some() {
            self.hush(device, now);
            self.show_next(now);
        }
        true
    }

    /// Takes away the open question once its time is over.
    pub fn expire(&mut self, now: Instant) -> bool {
        self.quiet.retain(|_, until| now < *until);
        let over = self.open().filter(|a| a.shown.is_some_and(|at| now.duration_since(at) >= OPEN_FOR));
        let Some((device, kind)) = over.map(|a| (a.device, a.kind)) else { return false };
        self.asks.pop_front();
        self.went_unanswered(device, kind, true);
        self.hush(device, now);
        self.show_next(now);
        true
    }

    fn hush(&mut self, device: DeviceId, now: Instant) {
        self.drop_waiting(|a| a.device == device);
        self.quiet.insert(device, now + QUIET_FOR);
    }

    /// Drops the questions `which` picks, none of which came up.
    fn drop_waiting(&mut self, which: impl Fn(&Ask) -> bool) {
        let (dropped, kept): (VecDeque<Ask>, _) = std::mem::take(&mut self.asks).into_iter().partition(which);
        self.asks = kept;
        for ask in dropped {
            self.went_unanswered(ask.device, ask.kind, false);
        }
    }

    fn went_unanswered(&mut self, device: DeviceId, kind: AskKind, seen: bool) {
        if kind == AskKind::Control {
            self.unanswered_control.insert(device, seen);
        }
    }

    fn show_next(&mut self, now: Instant) {
        self.drop_waiting(|a| a.shown.is_none() && now.duration_since(a.asked) >= WAITS_AT_MOST);
        if let Some(open) = self.asks.front_mut() {
            open.shown.get_or_insert(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: DeviceId = DeviceId([1; 32]);
    const B: DeviceId = DeviceId([2; 32]);

    fn open(asks: &Asks) -> Option<(DeviceId, AskKind)> {
        asks.open().map(|a| (a.device, a.kind))
    }

    #[test]
    fn the_first_question_stays_and_later_ones_wait() {
        let (mut asks, t) = (Asks::default(), Instant::now());
        assert!(asks.add(A, AskKind::Screen, None, t));
        let first = asks.open().unwrap().id;
        asks.add(B, AskKind::Screen, None, t);
        asks.add(A, AskKind::Webcam, None, t);
        assert!(!asks.add(A, AskKind::Screen, None, t), "asked already");
        assert!(asks.waits(A, AskKind::Screen) && asks.waits(B, AskKind::Screen));
        assert!(!asks.waits(B, AskKind::Webcam));
        assert_eq!(asks.open().unwrap().id, first);

        assert!(asks.answer(A, AskKind::Screen, true, t).is_some());
        assert_eq!(open(&asks), Some((B, AskKind::Screen)));
        assert_ne!(asks.open().unwrap().id, first, "the next question is another one");
    }

    fn asked(window: Option<&str>, run: u64) -> Option<MirrorStart> {
        Some(MirrorStart {
            max_size: 1280,
            fps: 30,
            bitrate: 4_000_000,
            audio: false,
            session: nectarlink_core::MIRROR_SCREEN,
            app: None,
            stay_awake: false,
            screen_off: false,
            watch: None,
            sound_only: false,
            display: None,
            app_user: None,
            window: window.map(str::to_owned),
            no_prompt: false,
            notification_key: None,
            camera: false,
            monitor: None,
            continue_open: false,
            run: Some(run),
        })
    }

    #[test]
    fn asked_again_the_question_stays_and_the_answer_is_for_the_newest() {
        let (mut asks, t) = (Asks::default(), Instant::now());
        assert!(asks.add(A, AskKind::Screen, asked(Some("1:2:3"), 4), t));
        assert!(!asks.add(A, AskKind::Screen, asked(None, 5), t));
        let answered = asks.answer(A, AskKind::Screen, true, t).unwrap().options.unwrap();
        assert_eq!(answered.run, Some(5), "the one it waits for");
        assert_eq!(answered.window.as_deref(), Some("1:2:3"), "and no more than was shown");
    }

    #[test]
    fn a_question_is_taken_back_by_its_number() {
        let (mut asks, t) = (Asks::default(), Instant::now());
        asks.add(A, AskKind::Webcam, asked(None, 5), t);
        asks.add(A, AskKind::Screen, asked(None, 6), t);
        asks.add(A, AskKind::Sound, None, t);
        asks.add(B, AskKind::Screen, asked(None, 5), t);
        assert!(!asks.withdraw_up_to(A, 4, t), "it has asked anew since");
        assert!(asks.withdraw_up_to(A, 5, t));
        assert!(!asks.waits(A, AskKind::Webcam));
        assert!(asks.waits(A, AskKind::Screen) && asks.waits(A, AskKind::Sound));
        assert!(asks.waits(B, AskKind::Screen), "another device's number");
        assert!(asks.withdraw_up_to(A, 6, t));
        assert!(!asks.waits(A, AskKind::Screen));
        assert_eq!(open(&asks), Some((A, AskKind::Sound)), "the next one comes up");
        assert!(asks.add(A, AskKind::Screen, asked(None, 7), t), "it isn't quiet for that");
    }

    #[test]
    fn an_answer_counts_only_for_the_question_it_was_given_to() {
        let (mut asks, t) = (Asks::default(), Instant::now());
        assert_eq!(asks.answer(A, AskKind::Screen, true, t), None, "nothing was asked");
        asks.add(A, AskKind::Screen, None, t);
        assert_eq!(asks.answer(A, AskKind::Webcam, true, t), None);
        assert_eq!(asks.answer(B, AskKind::Screen, true, t), None);
        assert_eq!(open(&asks), Some((A, AskKind::Screen)));
    }

    #[test]
    fn after_a_no_the_device_is_quiet_for_a_while() {
        let (mut asks, t) = (Asks::default(), Instant::now());
        asks.add(A, AskKind::Screen, None, t);
        asks.add(A, AskKind::Webcam, None, t);
        asks.add(B, AskKind::Control, None, t);
        assert!(asks.answer(A, AskKind::Screen, false, t).is_some());
        assert_eq!(open(&asks), Some((B, AskKind::Control)), "its other question goes too");
        assert!(!asks.add(A, AskKind::Sound, None, t + QUIET_FOR / 2));
        asks.answer(B, AskKind::Control, true, t);
        assert!(asks.add(A, AskKind::Sound, None, t + QUIET_FOR));
    }

    #[test]
    fn a_question_ends_by_itself_and_an_old_one_never_comes_up() {
        let (mut asks, t) = (Asks::default(), Instant::now());
        asks.add(A, AskKind::Screen, None, t);
        asks.add(B, AskKind::Screen, None, t);
        assert!(!asks.expire(t + OPEN_FOR / 2));
        assert!(asks.expire(t + OPEN_FOR));
        assert_eq!(asks.open(), None, "B's gave up long ago");
        assert!(!asks.add(A, AskKind::Screen, None, t + OPEN_FOR), "nobody answered: quiet for a while");
    }

    #[test]
    fn a_question_taken_back_twice_in_a_while_makes_the_device_quiet() {
        let (mut asks, t) = (Asks::default(), Instant::now());
        assert!(!asks.gave_up(A, AskKind::Screen, t), "nothing was asked");
        asks.add(A, AskKind::Screen, None, t);
        assert!(asks.gave_up(A, AskKind::Screen, t));
        assert!(asks.add(A, AskKind::Screen, None, t), "changing one's mind once is fine");
        asks.add(B, AskKind::Screen, None, t);
        assert!(asks.gave_up(A, AskKind::Screen, t));
        assert_eq!(open(&asks), Some((B, AskKind::Screen)), "another device's question comes up");
        assert!(!asks.add(A, AskKind::Screen, None, t + QUIET_FOR / 2));
        assert!(asks.add(A, AskKind::Screen, None, t + QUIET_FOR));
    }

    #[test]
    fn a_control_question_nobody_answered_may_come_again() {
        let (mut asks, t) = (Asks::default(), Instant::now());
        asks.add(A, AskKind::Control, None, t);
        assert!(asks.expire(t + OPEN_FOR));
        assert_eq!(asks.take_unanswered_control(), HashMap::from([(A, true)]));
        assert!(!asks.has_unanswered_control());
        // While the device is quiet it isn't shown.
        assert!(!asks.add(A, AskKind::Control, None, t + OPEN_FOR));
        assert_eq!(asks.take_unanswered_control(), HashMap::from([(A, false)]));

        // A no to another question of the device's isn't an answer to this one.
        let t = t + OPEN_FOR + QUIET_FOR;
        asks.add(A, AskKind::Screen, None, t);
        asks.add(A, AskKind::Control, None, t);
        asks.answer(A, AskKind::Screen, false, t);
        assert_eq!(asks.take_unanswered_control(), HashMap::from([(A, false)]));

        // Nor is one that waited too long behind another device's.
        asks.add(B, AskKind::Screen, None, t);
        asks.add(B, AskKind::Control, None, t);
        asks.withdraw(B, Some(AskKind::Screen), t + WAITS_AT_MOST);
        assert_eq!(asks.take_unanswered_control(), HashMap::from([(B, false)]));
    }

    #[test]
    fn an_answer_to_the_control_question_is_the_last_word() {
        for yes in [true, false] {
            let (mut asks, t) = (Asks::default(), Instant::now());
            asks.add(A, AskKind::Control, None, t);
            assert!(!asks.add(A, AskKind::Control, None, t), "it's up");
            assert!(asks.answer(A, AskKind::Control, yes, t).is_some());
            assert!(!asks.has_unanswered_control());
        }
    }

    #[test]
    fn a_device_that_leaves_takes_its_questions_along() {
        let (mut asks, t) = (Asks::default(), Instant::now());
        asks.add(A, AskKind::Screen, None, t);
        asks.add(A, AskKind::Sound, None, t);
        asks.add(B, AskKind::Control, None, t);
        assert!(asks.withdraw(A, Some(AskKind::Screen), t));
        assert_eq!(open(&asks), Some((A, AskKind::Sound)));
        assert!(asks.withdraw(A, None, t));
        assert_eq!(open(&asks), Some((B, AskKind::Control)));
        assert!(!asks.withdraw(A, None, t));
    }
}
