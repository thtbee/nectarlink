// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A decoder thread seen from outside. A call into a graphics driver can
//! block for good, and nothing ends such a thread (#1822). Who feeds it
//! notices, leaves it behind and starts another one.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// How long making a decoder may take: a slow disk, or a card that sleeps.
pub const STARTS_WITHIN: Duration = Duration::from_secs(15);
/// How long one packet may take. The decoder's own waits end well before, also
/// with a new decoder made in the middle.
pub const DECODES_WITHIN: Duration = Duration::from_secs(5);
/// From here on the thread may hang. A keyframe doesn't help it, and it asks
/// for one itself if it goes on.
const SLOW_AFTER: Duration = Duration::from_secs(1);

/// What a decoder thread is doing, and since when.
#[derive(Debug, Default)]
pub struct Watch {
    /// The start of what it's doing and how long that may take.
    doing: Mutex<Option<(Instant, Duration)>>,
    left: AtomicBool,
}

/// The thread is at something until this is dropped.
#[derive(Debug)]
pub struct Doing<'a>(&'a Watch);

impl Drop for Doing<'_> {
    fn drop(&mut self) {
        self.0.set(None);
    }
}

impl Watch {
    fn set(&self, doing: Option<(Instant, Duration)>) {
        *self.doing.lock().unwrap_or_else(|e| e.into_inner()) = doing;
    }

    /// The thread starts something at `now` that may take `within`.
    #[must_use]
    pub fn doing(&self, now: Instant, within: Duration) -> Doing<'_> {
        self.set(Some((now, within)));
        Doing(self)
    }

    fn at_it(&self, now: Instant) -> Option<(Duration, Duration)> {
        let doing = *self.doing.lock().unwrap_or_else(|e| e.into_inner());
        doing.map(|(since, within)| (now.saturating_duration_since(since), within))
    }

    /// Whether it has been at one thing for longer than that may take.
    pub fn hangs(&self, now: Instant) -> bool {
        self.at_it(now).is_some_and(|(took, within)| took > within)
    }

    /// Whether it has been at one thing for a while.
    pub fn is_slow(&self, now: Instant) -> bool {
        self.at_it(now).is_some_and(|(took, _)| took > SLOW_AFTER)
    }

    /// Gives the thread up: if it goes on after all, it ends without showing
    /// anything.
    pub fn leave(&self) {
        self.left.store(true, Ordering::Release);
    }

    pub fn was_left(&self) -> bool {
        self.left.load(Ordering::Acquire)
    }
}

/// What comes after a decoder that hung.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// The same again: a driver that restarted works then.
    Again,
    /// One on the processor, without the driver.
    Processor,
    /// Nothing: the stream can't be shown.
    GiveUp,
}

/// After the stream's `hangs`th decoder hung.
pub fn after(hangs: u32) -> Next {
    match hangs {
        0 | 1 => Next::Again,
        2 => Next::Processor,
        _ => Next::GiveUp,
    }
}

/// A decoder that takes every picture and never gives one back, without an
/// error. Each time it's waited for in vain, so the stream falls behind.
#[derive(Debug, Default)]
pub struct Silence(u32);

impl Silence {
    const IN_VAIN: u32 = 5;

    /// Counts a packet; `in_vain` when it had a picture and none came out.
    /// True once that happened too often in a row.
    pub fn packet(&mut self, in_vain: bool) -> bool {
        self.0 = if in_vain { self.0 + 1 } else { 0 };
        let silent = self.0 >= Self::IN_VAIN;
        if silent {
            self.0 = 0;
        }
        silent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_decoder_hangs_once_one_thing_takes_too_long() {
        let watch = Watch::default();
        let start = Instant::now();
        assert!(!watch.hangs(start + Duration::from_secs(3600)), "waiting for packets isn't hanging");
        let doing = watch.doing(start, DECODES_WITHIN);
        assert!(!watch.is_slow(start + SLOW_AFTER) && !watch.hangs(start + DECODES_WITHIN));
        assert!(watch.is_slow(start + SLOW_AFTER + Duration::from_millis(1)));
        assert!(watch.hangs(start + DECODES_WITHIN + Duration::from_millis(1)));
        drop(doing);
        assert!(!watch.hangs(start + Duration::from_secs(3600)), "it went on after all");
        // Making one may take longer.
        let _doing = watch.doing(start, STARTS_WITHIN);
        assert!(!watch.hangs(start + DECODES_WITHIN * 2));
        assert!(watch.hangs(start + STARTS_WITHIN * 2));
    }

    #[test]
    fn a_hanging_thread_is_noticed_from_another_one() {
        let watch = std::sync::Arc::new(Watch::default());
        let theirs = watch.clone();
        let (go_on, blocked) = std::sync::mpsc::channel::<()>();
        let (at_it, started) = std::sync::mpsc::channel::<()>();
        let thread = std::thread::spawn(move || {
            let _doing = theirs.doing(Instant::now(), Duration::from_millis(1));
            at_it.send(()).unwrap();
            let _ = blocked.recv();
            theirs.was_left()
        });
        started.recv().unwrap();
        assert!(watch.hangs(Instant::now() + Duration::from_secs(1)));
        watch.leave();
        go_on.send(()).unwrap();
        assert!(thread.join().unwrap(), "it knows it was left when it goes on");
    }

    #[test]
    fn a_hang_gets_one_more_try_then_the_processor() {
        assert_eq!([1, 2, 3, 4].map(after), [Next::Again, Next::Processor, Next::GiveUp, Next::GiveUp]);
    }

    #[test]
    fn a_decoder_that_gives_nothing_back_is_noticed() {
        let mut silence = Silence::default();
        for _ in 0..Silence::IN_VAIN - 1 {
            assert!(!silence.packet(true));
        }
        assert!(!silence.packet(false), "one came after all");
        let noticed = (1..=Silence::IN_VAIN * 2).filter(|_| silence.packet(true)).count();
        assert_eq!(noticed, 2, "and the next decoder has all its tries");
    }
}
