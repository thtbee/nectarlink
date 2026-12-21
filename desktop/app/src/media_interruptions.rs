// SPDX-License-Identifier: GPL-3.0-or-later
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
    AutomationPause,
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

/// An automation pauses PC media for good: nothing plays it again.
pub fn pause_for_automation() {
    if !cfg!(target_os = "macos") {
        send(Event::AutomationPause);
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
                Step::Pause => media_sessions::pause_for_call_now(),
                Step::Lower => call_volume::lower(),
                Step::Resume => media_sessions::resume_after_call_now(),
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

    fn notification(&mut self, media: CallMedia, now: Instant) {
        if self.call.is_none() {
            let media = self.notification.map_or(media, |(current, _)| current);
            self.notification = Some((media, now + SOUND_WINDOW));
        }
    }

    /// NectarLink is quitting: a notification's pause or lowering is undone,
    /// but media a call paused stays paused while the call goes on, as before
    /// this worker. `call_volume::close` puts a lowered volume back after this.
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
            Ok(Event::AutomationPause) => {
                // A permanent pause supersedes a temporary notification pause.
                let notification_paused =
                    state.notification.is_some_and(|(media, _)| media == CallMedia::Pause);
                if notification_paused {
                    state.notification = None;
                }
                media_sessions::pause_for_automation_now(notification_paused);
                continue;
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
        let mut calls = OngoingCalls::default();
        let mut state = Interruptions::default();
        let mut steps = Vec::new();
        for &(device, update, quiet_ringing) in updates {
            let before = state.effects();
            match update {
                "ringing" | "active" => state.call_ongoing(calls.ongoing(device, media, true, quiet_ringing)),
                "ended" => {
                    if calls.ended(device) {
                        state.calls_ended();
                    }
                }
                other => panic!("no call state {other}"),
            }
            steps.extend(state.effects().steps(before));
        }
        steps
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
}
