// SPDX-License-Identifier: GPL-3.0-or-later
//! Serializes temporary PC media changes for phone calls and notification sounds.

use std::{
    sync::{
        OnceLock,
        atomic::{AtomicU8, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    time::{Duration, Instant},
};

use crate::{call_volume, platform::media_sessions, settings::CallMedia};

const SOUND_WINDOW: Duration = Duration::from_millis(1500);
static NOTIFICATION_MEDIA: AtomicU8 = AtomicU8::new(CallMedia::Nothing as u8);
static WORKER: OnceLock<Option<Sender<Event>>> = OnceLock::new();

enum Event {
    Notification(CallMedia),
    CallOngoing(Option<CallMedia>),
    CallsEnded,
    CallSoundHere,
    AutomationPause,
    Close(Sender<()>),
}

pub fn set_notification_media(value: &str) {
    NOTIFICATION_MEDIA.store(CallMedia::parse_or(value, CallMedia::Nothing) as u8, Ordering::Relaxed);
}

pub fn notification(sounded: bool) {
    let media = CallMedia::ALL[usize::from(NOTIFICATION_MEDIA.load(Ordering::Relaxed))];
    if let Some(media) = notification_mode(sounded, media) {
        send(Event::Notification(media));
    }
}

fn notification_mode(sounded: bool, media: CallMedia) -> Option<CallMedia> {
    (sounded && media != CallMedia::Nothing).then_some(media)
}

pub fn call_ongoing(media: Option<CallMedia>) {
    send(Event::CallOngoing(media));
}

pub fn calls_ended() {
    send(Event::CallsEnded);
}

pub fn call_sound_here() {
    send(Event::CallSoundHere);
}

pub fn pause_for_automation() {
    send(Event::AutomationPause);
}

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

    fn apply(self, before: Self) {
        if self.paused && !before.paused {
            media_sessions::pause_for_call_now();
        }
        if self.lowered && !before.lowered {
            call_volume::lower();
        }
        if !self.paused && before.paused {
            media_sessions::resume_after_call_now();
        }
        if !self.lowered && before.lowered {
            call_volume::restore();
        }
    }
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

    fn notification(&mut self, media: CallMedia, now: Instant) {
        if self.call.is_none() {
            let media = self.notification.map_or(media, |(current, _)| current);
            self.notification = Some((media, now + SOUND_WINDOW));
        }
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
            Ok(Event::CallsEnded) => state.call = None,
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
                Effects::default().apply(before);
                let _ = done.send(());
                break;
            }
            Err(RecvTimeoutError::Timeout) => state.expire(now),
            Err(RecvTimeoutError::Disconnected) => {
                Effects::default().apply(before);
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
        state.call = None;
        assert_eq!(state.effects(), Effects::default());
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
        state.call = None;
        state.notification(CallMedia::Pause, now);
        assert!(state.effects().paused);
        state.expire(now + SOUND_WINDOW);
        assert_eq!(state.effects(), Effects::default());
    }
}
