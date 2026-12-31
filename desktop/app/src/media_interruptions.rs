// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What PC media does for a moment while a phone call or a phone's
//! notification sound goes on (#1090): paused, or this PC's volume lowered,
//! and put back afterwards. One worker thread does every pause, lowering and
//! putting back in order, so a notification sound never undoes what a call
//! did, and a call takes over from a notification that was still going.

use std::{
    sync::{
        OnceLock,
        atomic::{AtomicU8, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    time::{Duration, Instant},
};

use crate::{call_volume, platform::media_sessions, settings::CallMedia};

/// How long after the last notification sound the media comes back.
const SOUND_WINDOW: Duration = Duration::from_millis(1500);
/// Media during notification sounds: a [`CallMedia`], by its place in `CallMedia::ALL`.
static NOTIFICATION_MEDIA: AtomicU8 = AtomicU8::new(CallMedia::Nothing as u8);

// Keep the stored choice intact when the platform has no local player sessions.
pub fn effective(media: CallMedia, can_pause: bool) -> CallMedia {
    if !can_pause && media == CallMedia::Pause { CallMedia::Nothing } else { media }
}
static WORKER: OnceLock<Option<Sender<Event>>> = OnceLock::new();

enum Event {
    Notification(CallMedia),
    CallOngoing(Option<CallMedia>),
    CallsEnded,
    CallSoundHere,
    RulePause(RulePause),
    Close(Sender<()>),
}

/// The setting changed (or was read at start).
pub fn set_notification_media(value: &str) {
    NOTIFICATION_MEDIA.store(CallMedia::parse_or(value, CallMedia::Nothing) as u8, Ordering::Relaxed);
}

/// A phone notification arrived; `sounded` when it made a sound on the phone.
pub fn notification(sounded: bool) {
    let media = CallMedia::ALL
        .get(usize::from(NOTIFICATION_MEDIA.load(Ordering::Relaxed)))
        .copied()
        .unwrap_or(CallMedia::Nothing);
    if let Some(media) = notification_mode(sounded, effective(media, !cfg!(target_os = "macos"))) {
        send(Event::Notification(media));
    }
}

fn notification_mode(sounded: bool, media: CallMedia) -> Option<CallMedia> {
    (sounded && media != CallMedia::Nothing).then_some(media)
}

/// A call rings or goes on; `media` is what to do now, if anything.
pub fn call_ongoing(media: Option<CallMedia>) {
    send(Event::CallOngoing(media));
}

/// No call rings or goes on any more: what the calls did is undone.
pub fn calls_ended() {
    send(Event::CallsEnded);
}

/// The call's sound moved to this PC: a lowered volume comes back and the media pauses instead.
pub fn call_sound_here() {
    send(Event::CallSoundHere);
}

/// How long a trigger-action rule's "Pause PC media" lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RulePause {
    /// For the call that rings: what it paused plays again when the call
    /// ends, as media paused by Media during calls does (#1618).
    ForTheCall,
    /// For good: nothing plays it again.
    ForGood,
}

/// A trigger-action rule pauses PC media.
pub fn pause_for_rule(pause: RulePause) {
    if !cfg!(target_os = "macos") {
        send(Event::RulePause(pause));
    }
}

/// NectarLink is quitting: returns once a notification's change is undone.
pub fn close() {
    if let Some(worker) = WORKER.get_or_init(|| None) {
        let (done, wait) = mpsc::channel();
        if worker.send(Event::Close(done)).is_ok() {
            let _ = wait.recv();
        }
    }
}

fn send(event: Event) {
    if let Some(worker) = WORKER.get_or_init(|| {
        let (sender, receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("media-interruptions".into())
            .spawn(move || run(receiver))
            .ok()
            .map(|_| sender)
    }) {
        let _ = worker.send(event);
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Effects {
    paused: bool,
    lowered: bool,
}

impl Effects {
    fn add(&mut self, media: CallMedia) {
        match media {
            CallMedia::Pause => self.paused = true,
            CallMedia::Lower => self.lowered = true,
            CallMedia::Nothing => {}
        }
    }

    /// What going from `before` to these effects does, in order.
    fn steps(self, before: Self) -> Vec<Step> {
        [
            (self.paused && !before.paused, Step::Pause),
            (self.lowered && !before.lowered, Step::Lower),
            (!self.paused && before.paused, Step::Resume),
            (!self.lowered && before.lowered, Step::Restore),
        ]
        .into_iter()
        .filter_map(|(due, step)| due.then_some(step))
        .collect()
    }

    fn apply(self, before: Self) {
        for step in self.steps(before) {
            match step {
                Step::Pause => {
                    media_sessions::pause_for_call_now();
                    crate::video_player::pause_for_call();
                }
                Step::Lower => call_volume::lower(),
                Step::Resume => {
                    media_sessions::resume_after_call_now();
                    crate::video_player::resume_after_call();
                }
                Step::Restore => call_volume::restore(),
            }
        }
    }
}

/// One thing done to this PC's media.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Pause,
    Lower,
    Resume,
    Restore,
}

#[derive(Default)]
struct Interruptions {
    // Some even for a quiet call or when the call setting is Nothing.
    call: Option<Effects>,
    notification: Option<(CallMedia, Instant)>,
}

impl Interruptions {
    fn effects(&self) -> Effects {
        let mut effects = self.call.unwrap_or_default();
        if let Some((media, _)) = self.notification {
            effects.add(media);
        }
        effects
    }

    fn call_ongoing(&mut self, media: Option<CallMedia>) {
        self.notification = None;
        let effects = self.call.get_or_insert_default();
        if let Some(media) = media {
            effects.add(media);
        }
    }

    /// No call rings or goes on any more.
    fn calls_ended(&mut self) {
        self.call = None;
    }

    /// A rule paused PC media: one for the call that rings pauses it for the
    /// call going on, as if Media during calls had, so the same list of what
    /// was paused plays it again when the call ends. False when the pause is
    /// for good, which the worker does itself (also a ring's with no call
    /// going on, as nothing would undo it). A ring's call is going on by
    /// then: `core_host` hands each event to `calls` before `automations`.
    fn rule_pause(&mut self, pause: RulePause) -> bool {
        match (&mut self.call, pause) {
            (Some(call), RulePause::ForTheCall) => {
                call.paused = true;
                true
            }
            _ => false,
        }
    }

    fn notification(&mut self, media: CallMedia, now: Instant) {
        if self.call.is_none() {
            let media = self.notification.map_or(media, |(current, _)| current);
            self.notification = Some((media, now + SOUND_WINDOW));
        }
    }

    /// NectarLink is quitting: a notification's pause or lowering is undone,
    /// but media a call paused stays paused while the call goes on, as before
    /// this worker. `speakers::close` puts a lowered volume back after this.
    fn at_close(&self) -> Effects {
        Effects { paused: self.call.is_some_and(|c| c.paused), lowered: false }
    }

    fn expire(&mut self, now: Instant) {
        if self.notification.is_some_and(|(_, until)| now >= until) {
            self.notification = None;
        }
    }
}

fn run(receiver: Receiver<Event>) {
    let mut state = Interruptions::default();
    loop {
        let event = match state.notification {
            Some((_, until)) => receiver.recv_timeout(until.saturating_duration_since(Instant::now())),
            None => receiver.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let before = state.effects();
        let now = Instant::now();
        match event {
            Ok(Event::Notification(media)) => state.notification(media, now),
            Ok(Event::CallOngoing(media)) => state.call_ongoing(media),
            Ok(Event::CallsEnded) => state.calls_ended(),
            Ok(Event::CallSoundHere) => {
                if let Some(call) = &mut state.call
                    && call.lowered
                    && call_volume::lowered()
                {
                    *call = Effects { paused: true, lowered: false };
                }
            }
            Ok(Event::RulePause(pause)) => {
                if !state.rule_pause(pause) {
                    // A permanent pause supersedes a temporary notification pause.
                    let notification_paused =
                        state.notification.is_some_and(|(media, _)| media == CallMedia::Pause);
                    if notification_paused {
                        state.notification = None;
                    }
                    media_sessions::pause_for_automation_now(notification_paused);
                    if notification_paused {
                        crate::video_player::pause();
                    } else {
                        crate::video_player::pause_for_rule();
                    }
                    continue;
                }
            }
            Ok(Event::Close(done)) => {
                state.at_close().apply(before);
                let _ = done.send(());
                break;
            }
            Err(RecvTimeoutError::Timeout) => state.expire(now),
            Err(RecvTimeoutError::Disconnected) => {
                state.at_close().apply(before);
                break;
            }
        }
        state.effects().apply(before);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_player_sessions_leave_pause_inert_without_changing_volume() {
        assert_eq!(effective(CallMedia::Pause, false), CallMedia::Nothing);
        assert_eq!(effective(CallMedia::Pause, true), CallMedia::Pause);
        assert_eq!(effective(CallMedia::Lower, false), CallMedia::Lower);
        assert_eq!(effective(CallMedia::Nothing, false), CallMedia::Nothing);
    }

    #[test]
    fn quiet_notifications_and_the_default_setting_leave_media_alone() {
        assert_eq!(notification_mode(false, CallMedia::Lower), None);
        assert_eq!(notification_mode(false, CallMedia::Pause), None);
        assert_eq!(notification_mode(true, CallMedia::Nothing), None);
        assert_eq!(CallMedia::parse_or("unknown", CallMedia::Nothing), CallMedia::Nothing);
        assert_eq!(notification_mode(true, CallMedia::Pause), Some(CallMedia::Pause));
    }

    #[test]
    fn a_burst_keeps_the_original_effect_until_the_last_sound_ends() {
        let now = Instant::now();
        let mut state = Interruptions::default();
        state.notification(CallMedia::Lower, now);
        let lowered = state.effects();
        assert!(lowered.lowered);
        let next = now + SOUND_WINDOW / 2;
        state.notification(CallMedia::Pause, next);
        state.expire(now + SOUND_WINDOW);
        assert_eq!(state.effects(), lowered);
        state.expire(next + SOUND_WINDOW);
        assert_eq!(state.effects(), Effects::default());
    }

    #[test]
    fn a_call_takes_over_an_existing_duck_until_the_call_ends() {
        let now = Instant::now();
        let mut state = Interruptions::default();
        state.notification(CallMedia::Lower, now);
        let lowered = state.effects();
        state.call_ongoing(Some(CallMedia::Lower));
        assert_eq!(state.effects(), lowered);
        state.notification(CallMedia::Pause, now);
        state.expire(now + SOUND_WINDOW);
        assert_eq!(state.effects(), lowered);
        assert!(state.notification.is_none());
        state.calls_ended();
        assert_eq!(state.effects(), Effects::default());
    }

    #[test]
    fn quitting_undoes_a_notification_but_not_a_call_pause() {
        let now = Instant::now();
        let mut state = Interruptions::default();
        state.notification(CallMedia::Pause, now);
        assert_eq!(state.at_close(), Effects::default());

        state.call_ongoing(Some(CallMedia::Pause));
        assert_eq!(state.at_close(), Effects { paused: true, lowered: false });

        let mut lowered = Interruptions::default();
        lowered.call_ongoing(Some(CallMedia::Lower));
        assert_eq!(lowered.at_close(), Effects::default());
    }

    #[test]
    fn a_quiet_call_blocks_notifications_and_can_pause_when_answered() {
        let now = Instant::now();
        let mut state = Interruptions::default();
        state.notification(CallMedia::Lower, now);
        state.call_ongoing(None);
        assert_eq!(state.effects(), Effects::default());
        state.notification(CallMedia::Pause, now);
        assert_eq!(state.effects(), Effects::default());
        state.call_ongoing(Some(CallMedia::Pause));
        state.expire(now + SOUND_WINDOW);
        assert!(state.effects().paused);
        state.calls_ended();
        state.notification(CallMedia::Pause, now);
        assert!(state.effects().paused);
        state.expire(now + SOUND_WINDOW);
        assert_eq!(state.effects(), Effects::default());
    }

    // ---- Calls from start to end (#1618) ----

    use nectarlink_core::DeviceId;

    use crate::calls::OngoingCalls;

    const PIXEL: DeviceId = DeviceId([1; 32]);
    const TABLET: DeviceId = DeviceId([2; 32]);

    /// A call update as `calls::changed` passes it on: the phone, its state,
    /// and whether it rings quietly on the phone (and quiet calls are skipped).
    type Update = (DeviceId, &'static str, bool);

    /// Runs `updates` the way `calls::note_call_ongoing`, `calls::note_call_ended`
    /// and the worker do, and gives what was done to the media.
    fn drive(media: CallMedia, updates: &[Update]) -> Vec<Step> {
        let (steps, for_good) = drive_with_rules(media, &[], updates);
        assert_eq!(for_good, 0);
        steps
    }

    /// What happens to this PC's media, as a player would see it.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Seen {
        Step(Step),
        /// A rule paused it for good.
        PausedForGood,
        /// The user played or paused the player themselves.
        UserPlays,
        UserPauses,
    }

    /// As [`drive`], with a "Pause PC media" rule for each of `rules`'
    /// triggers, run after the call is seen to as `core_host` hands an event
    /// to `calls` and then `automations`. Besides the calls' updates,
    /// `updates` may say the phone moved away, or that the user played or
    /// paused the player.
    fn run(media: CallMedia, rules: &[&str], updates: &[Update], mut seen: impl FnMut(Seen)) {
        use crate::automations::{self, AutomationRule};
        let rules: Vec<_> = rules
            .iter()
            .map(|trigger| AutomationRule {
                id: (*trigger).into(),
                name: (*trigger).into(),
                enabled: true,
                trigger: (*trigger).into(),
                action_kind: automations::ACTION_PAUSE_PC_MEDIA.into(),
                action_arg: String::new(),
                device: None,
            })
            .collect();
        let mut calls = OngoingCalls::default();
        let mut state = Interruptions::default();
        // One event for the worker: what it changed, in order.
        let event =
            |state: &mut Interruptions, seen: &mut dyn FnMut(Seen), f: &mut dyn FnMut(&mut Interruptions)| {
                let before = state.effects();
                f(state);
                state.effects().steps(before).into_iter().for_each(|step| seen(Seen::Step(step)));
            };
        for &(device, update, quiet_ringing) in updates {
            let trigger = match update {
                "ringing" | "active" => {
                    let now = calls.ongoing(device, "1", media, true, quiet_ringing);
                    event(&mut state, &mut seen, &mut |s| s.call_ongoing(now));
                    (update == "ringing").then_some(automations::TRIGGER_CALL_RINGING)
                }
                "ended" => {
                    if calls.ended(device, Some("1")) {
                        event(&mut state, &mut seen, &mut |s| s.calls_ended());
                    }
                    Some(automations::TRIGGER_CALL_ENDED)
                }
                "moved away" => Some(automations::TRIGGER_PHONE_MOVED_AWAY),
                "user plays" => {
                    seen(Seen::UserPlays);
                    None
                }
                "user pauses" => {
                    seen(Seen::UserPauses);
                    None
                }
                other => panic!("no update {other}"),
            };
            for rule in trigger.map(|t| automations::matching_rules(&rules, t, &device)).unwrap_or_default() {
                let mut for_the_call = false;
                let pause = automations::rule_pause(&rule.trigger);
                event(&mut state, &mut seen, &mut |s| for_the_call = s.rule_pause(pause));
                if !for_the_call {
                    seen(Seen::PausedForGood);
                }
            }
        }
    }

    /// The steps [`run`] took, and how many times a rule paused for good.
    fn drive_with_rules(media: CallMedia, rules: &[&str], updates: &[Update]) -> (Vec<Step>, usize) {
        let (mut steps, mut for_good) = (Vec::new(), 0);
        run(media, rules, updates, |seen| match seen {
            Seen::Step(step) => steps.push(step),
            Seen::PausedForGood => for_good += 1,
            Seen::UserPlays | Seen::UserPauses => {}
        });
        (steps, for_good)
    }

    const ANSWERED: &[Update] = &[
        (PIXEL, "ringing", false),
        (PIXEL, "ringing", false),
        (PIXEL, "active", false),
        (PIXEL, "ended", false),
    ];
    const DECLINED_OR_MISSED: &[Update] = &[(PIXEL, "ringing", false), (PIXEL, "ended", false)];
    const OUTGOING: &[Update] = &[(PIXEL, "active", false), (PIXEL, "ended", false)];

    #[test]
    fn media_paused_for_a_call_plays_again_when_it_ends() {
        for updates in [ANSWERED, DECLINED_OR_MISSED, OUTGOING] {
            assert_eq!(drive(CallMedia::Pause, updates), [Step::Pause, Step::Resume], "{updates:?}");
        }
    }

    #[test]
    fn a_volume_lowered_for_a_call_comes_back_when_it_ends() {
        for updates in [ANSWERED, DECLINED_OR_MISSED, OUTGOING] {
            assert_eq!(drive(CallMedia::Lower, updates), [Step::Lower, Step::Restore], "{updates:?}");
        }
    }

    #[test]
    fn nothing_leaves_media_alone() {
        for updates in [ANSWERED, DECLINED_OR_MISSED, OUTGOING] {
            assert!(drive(CallMedia::Nothing, updates).is_empty(), "{updates:?}");
        }
    }

    #[test]
    fn a_quiet_call_pauses_only_once_answered_and_plays_again_after() {
        let answered = [
            (PIXEL, "ringing", true),
            (PIXEL, "ringing", true),
            (PIXEL, "active", false),
            (PIXEL, "ended", false),
        ];
        assert_eq!(drive(CallMedia::Pause, &answered), [Step::Pause, Step::Resume]);
        let missed = [(PIXEL, "ringing", true), (PIXEL, "ended", false)];
        assert!(drive(CallMedia::Pause, &missed).is_empty());
    }

    #[test]
    fn media_plays_again_only_when_every_phones_call_ended() {
        let updates = [
            (PIXEL, "ringing", false),
            (TABLET, "ringing", false),
            (PIXEL, "ended", false),
            (TABLET, "active", false),
            (TABLET, "ended", false),
        ];
        assert_eq!(drive(CallMedia::Pause, &updates), [Step::Pause, Step::Resume]);
        // An end from a phone with no call (sent again, or the link dropped after it) changes nothing.
        let again = [(PIXEL, "ringing", false), (PIXEL, "ended", false), (PIXEL, "ended", false)];
        assert_eq!(drive(CallMedia::Pause, &again), [Step::Pause, Step::Resume]);
    }

    #[test]
    fn a_second_call_after_the_first_pauses_and_resumes_again() {
        let updates = [ANSWERED, OUTGOING].concat();
        assert_eq!(drive(CallMedia::Pause, &updates), [Step::Pause, Step::Resume, Step::Pause, Step::Resume]);
    }

    // ---- "When phone rings: Pause PC media" (#1618) ----

    use crate::automations::{TRIGGER_CALL_ENDED, TRIGGER_CALL_RINGING, TRIGGER_PHONE_MOVED_AWAY};

    const QUIET_ANSWERED: &[Update] =
        &[(PIXEL, "ringing", true), (PIXEL, "active", false), (PIXEL, "ended", false)];

    #[test]
    fn a_ring_rules_pause_is_the_calls_and_is_undone_with_it() {
        for updates in [ANSWERED, DECLINED_OR_MISSED, QUIET_ANSWERED] {
            let ring = &[TRIGGER_CALL_RINGING][..];
            // Media during calls paused first: the rule has nothing more to do.
            assert_eq!(
                drive_with_rules(CallMedia::Pause, ring, updates),
                (vec![Step::Pause, Step::Resume], 0)
            );
            // A quiet ring is paused only by the rule, and lowered once answered.
            let lowered = if std::ptr::eq(updates, QUIET_ANSWERED) {
                vec![Step::Pause, Step::Lower, Step::Resume, Step::Restore]
            } else {
                vec![Step::Lower, Step::Pause, Step::Resume, Step::Restore]
            };
            assert_eq!(drive_with_rules(CallMedia::Lower, ring, updates), (lowered, 0), "{updates:?}");
            assert_eq!(
                drive_with_rules(CallMedia::Nothing, ring, updates),
                (vec![Step::Pause, Step::Resume], 0)
            );
        }
        // A rule for when the call ends, as well, pauses for good after it.
        let both = [TRIGGER_CALL_RINGING, TRIGGER_CALL_ENDED];
        assert_eq!(
            drive_with_rules(CallMedia::Nothing, &both, ANSWERED),
            (vec![Step::Pause, Step::Resume], 1)
        );
    }

    #[test]
    fn a_ring_rule_pauses_once_however_often_the_phone_says_it_rings() {
        let ring = [TRIGGER_CALL_RINGING];
        let updates = [ANSWERED, ANSWERED].concat();
        assert_eq!(
            drive_with_rules(CallMedia::Nothing, &ring, &updates),
            (vec![Step::Pause, Step::Resume, Step::Pause, Step::Resume], 0)
        );
    }

    #[test]
    fn a_rule_run_by_anything_but_a_ring_pauses_for_good() {
        let away = [TRIGGER_PHONE_MOVED_AWAY];
        let updates = [(PIXEL, "moved away", false), ANSWERED[0], ANSWERED[2], ANSWERED[3]];
        assert_eq!(drive_with_rules(CallMedia::Nothing, &away, &updates), (vec![], 1));
        let during_a_call = [ANSWERED[0], (PIXEL, "moved away", false), ANSWERED[3]];
        assert_eq!(
            drive_with_rules(CallMedia::Lower, &away, &during_a_call),
            (vec![Step::Lower, Step::Restore], 1)
        );
    }

    #[test]
    fn a_ring_with_no_call_going_on_pauses_for_good() {
        let mut state = Interruptions::default();
        assert!(!state.rule_pause(RulePause::ForTheCall));
        assert_eq!(state.effects(), Effects::default());
        state.call_ongoing(None);
        assert!(!state.rule_pause(RulePause::ForGood));
        assert_eq!(state.effects(), Effects::default());
        assert!(state.rule_pause(RulePause::ForTheCall));
        assert!(state.effects().paused);
    }

    /// One browser tab, paused and played as Windows' sessions are, with
    /// the list of what was paused for a call that `resume_after_call_now`
    /// goes by: whether it plays once `updates` are done.
    #[cfg(windows)]
    fn plays_after(playing: bool, media: CallMedia, rules: &[&str], updates: &[Update]) -> bool {
        use crate::platform::media_sessions::PausedForCall;
        const TAB: &str = "Chrome";
        let mut playing = playing;
        let mut paused_for_call = PausedForCall::default();
        let mut clock = Instant::now();
        run(media, rules, updates, |seen| {
            clock += Duration::from_secs(1);
            match seen {
                Seen::Step(Step::Pause) if playing => {
                    playing = false;
                    paused_for_call.record_paused(TAB.into(), clock);
                }
                Seen::Step(Step::Resume) => {
                    if paused_for_call.take_to_resume().contains(TAB) && !playing {
                        playing = true;
                    }
                }
                Seen::Step(_) => {}
                Seen::PausedForGood | Seen::UserPauses => playing = false,
                Seen::UserPlays => playing = true,
            }
            // The sessions are looked at after every change.
            paused_for_call.observe(TAB, playing, clock + Duration::from_millis(500));
        });
        playing
    }

    #[cfg(windows)]
    #[test]
    fn a_tab_paused_by_a_ring_rule_plays_again_after_the_call() {
        let ring = [TRIGGER_CALL_RINGING];
        for media in [CallMedia::Pause, CallMedia::Lower, CallMedia::Nothing] {
            for updates in [ANSWERED, DECLINED_OR_MISSED, QUIET_ANSWERED] {
                assert!(plays_after(true, media, &ring, updates), "{media:?} {updates:?}");
                // A tab that wasn't playing isn't started.
                assert!(!plays_after(false, media, &ring, updates), "{media:?} {updates:?}");
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_tab_the_user_played_during_the_call_stays_as_they_left_it() {
        let ring = [TRIGGER_CALL_RINGING];
        let played = [ANSWERED[0], ANSWERED[2], (PIXEL, "user plays", false), ANSWERED[3]];
        let played_and_paused = [
            ANSWERED[0],
            (PIXEL, "user plays", false),
            ANSWERED[2],
            (PIXEL, "user pauses", false),
            ANSWERED[3],
        ];
        for media in [CallMedia::Pause, CallMedia::Lower, CallMedia::Nothing] {
            assert!(plays_after(true, media, &ring, &played), "{media:?}");
            assert!(!plays_after(true, media, &ring, &played_and_paused), "{media:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_tab_paused_by_a_rule_run_by_anything_else_stays_paused() {
        let away = [TRIGGER_PHONE_MOVED_AWAY];
        let before = [(PIXEL, "moved away", false), ANSWERED[0], ANSWERED[2], ANSWERED[3]];
        let during = [ANSWERED[0], (PIXEL, "moved away", false), ANSWERED[2], ANSWERED[3]];
        for media in [CallMedia::Pause, CallMedia::Lower, CallMedia::Nothing] {
            assert!(!plays_after(true, media, &away, &before), "{media:?}");
        }
        // Paused for the call first, it plays again with the call's end.
        assert!(plays_after(true, CallMedia::Pause, &away, &during));
        for media in [CallMedia::Lower, CallMedia::Nothing] {
            assert!(!plays_after(true, media, &away, &during), "{media:?}");
        }
    }
}
