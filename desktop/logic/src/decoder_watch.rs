// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Decoder threads seen from outside. A call into a graphics driver can block
//! for good, and nothing ends such a thread (#1822). It's left behind, and
//! another decoder takes its place.
//!
//! Someone looks at them all every second, and the time between two looks is
//! what they spent. So a PC that slept in the middle of a picture, or an app
//! that stood still as a whole, isn't a decoder that hangs.

use std::{
    sync::{
        Arc, Mutex, MutexGuard, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// How often the decoders are looked at.
pub const LOOK_EVERY: Duration = Duration::from_secs(1);
/// What passed between two looks counts up to here; the rest was sleep.
const MOST_BETWEEN: Duration = Duration::from_secs(2);
/// How long making a decoder may take: a slow disk, or a card that sleeps.
const STARTS_WITHIN: Duration = Duration::from_secs(15);
/// How long one packet may take on a card. The decoder's own waits end well before.
const DECODES_WITHIN: Duration = Duration::from_secs(5);
/// The same on the processor. There's no driver to hang in, so it's given the
/// time to go on by itself, and after this it won't.
const PROCESSOR_WITHIN: Duration = Duration::from_secs(60);
/// From here on the thread may hang. A keyframe doesn't help it, and it asks
/// for one itself if it goes on.
const SLOW_AFTER: Duration = Duration::from_secs(1);

/// How long a hang counts. One now and one in some hours are two stalls; two
/// within this are a driver that doesn't work.
const FORGOTTEN_AFTER: Duration = Duration::from_secs(10 * 60);
/// So many threads may hang in a driver at once before no more go there.
const MOST_STUCK: usize = 4;

type OnHang = Box<dyn Fn(&Watch) + Send + Sync>;

/// What a decoder thread is doing, and for how long.
#[derive(Default)]
pub struct Watch {
    state: Mutex<State>,
    left: AtomicBool,
    on_hang: Option<OnHang>,
}

#[derive(Debug, Default)]
struct State {
    /// How long what it's doing may take; `None` while it waits for packets.
    within: Option<Duration>,
    /// How long it has been at it, from the first look on.
    spent: Option<Duration>,
    hangs: bool,
    on_card: bool,
    last_try: bool,
}

impl std::fmt::Debug for Watch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watch").field("state", &self.state).field("left", &self.left).finish_non_exhaustive()
    }
}

/// The thread is at something until this is dropped.
#[derive(Debug)]
pub struct Doing<'a>(&'a Watch);

impl Drop for Doing<'_> {
    fn drop(&mut self) {
        self.0.now_at(None);
    }
}

impl Watch {
    /// `on_hang` is called with each look while the thread hangs, until it's left.
    pub fn new(on_hang: impl Fn(&Watch) + Send + Sync + 'static) -> Watch {
        Watch { on_hang: Some(Box::new(on_hang)), ..Watch::default() }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn now_at(&self, within: Option<Duration>) {
        let mut state = self.state();
        *state = State { within, on_card: state.on_card, last_try: state.last_try, ..State::default() };
    }

    /// The thread takes a packet, with a decoder on a card or on the processor.
    #[must_use]
    pub fn doing(&self, on_card: bool) -> Doing<'_> {
        self.state().on_card = on_card;
        self.now_at(Some(DECODES_WITHIN));
        Doing(self)
    }

    /// The thread makes a decoder, which may open a card.
    #[must_use]
    pub fn starting(&self, on_card: bool) -> Doing<'_> {
        self.makes_decoder(on_card);
        Doing(self)
    }

    /// The same in the middle of something: the rest of it has that long too.
    pub fn makes_decoder(&self, on_card: bool) {
        self.state().on_card = on_card;
        self.now_at(Some(STARTS_WITHIN));
    }

    /// Adds `passed` to what the thread is at. How long it has been at it, if
    /// that's now too long for the first time.
    fn look(&self, passed: Duration) -> Option<Duration> {
        let mut state = self.state();
        let within = state.within?;
        // It may have begun just before this look.
        let spent = state.spent.map_or(Duration::ZERO, |spent| spent + passed);
        state.spent = Some(spent);
        let within = if state.on_card { within } else { PROCESSOR_WITHIN };
        if state.hangs || spent <= within {
            return None;
        }
        state.hangs = true;
        Some(spent)
    }

    /// Whether it has been at one thing for longer than that may take.
    pub fn hangs(&self) -> bool {
        self.state().hangs
    }

    /// Whether it has been at one thing for a while.
    pub fn is_slow(&self) -> bool {
        self.state().spent.is_some_and(|spent| spent >= SLOW_AFTER)
    }

    /// Whether what it's at can hang in a graphics driver.
    pub fn on_card(&self) -> bool {
        self.state().on_card
    }

    /// Whether the thread's decoder was made while the cards were off: there's
    /// nothing after it, on a card or not. That's over once the cards are on.
    pub fn last_try(&self, last: bool) {
        self.state().last_try = last;
    }

    /// Whether another decoder can help the stream when this one hangs. Without
    /// an end to it, each would leave one more thread behind.
    pub fn another_may_help(&self) -> bool {
        let state = self.state();
        state.on_card && !state.last_try
    }

    /// Tells who feeds the thread that it hangs.
    pub fn tell(&self) {
        if let Some(on_hang) = &self.on_hang {
            on_hang(self);
        }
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

/// The app's decoder threads, and when any of them hung.
#[derive(Debug, Default)]
pub struct Hangs {
    watches: Vec<Weak<Watch>>,
    /// When hangs were noticed in the last [`FORGOTTEN_AFTER`]. Several windows
    /// that hang together are one.
    noticed: Vec<Instant>,
    /// Threads that hang in a driver now, those left behind too.
    stuck: usize,
    looked: Option<Instant>,
}

impl Hangs {
    pub const fn new() -> Hangs {
        Hangs { watches: Vec::new(), noticed: Vec::new(), stuck: 0, looked: None }
    }

    /// Looks after a thread from now on, for as long as it lives, also when
    /// nobody feeds it any more.
    pub fn add(&mut self, watch: &Arc<Watch>) {
        self.watches.push(Arc::downgrade(watch));
    }

    /// Looks at every thread. Those that hang and weren't left yet.
    pub fn look(&mut self, now: Instant) -> Vec<Arc<Watch>> {
        let passed = self.looked.map_or(Duration::ZERO, |at| now.saturating_duration_since(at));
        self.looked = Some(now);
        self.watches.retain(|watch| watch.strong_count() > 0);
        self.noticed.retain(|&at| now.saturating_duration_since(at) < FORGOTTEN_AFTER);
        let watches: Vec<Arc<Watch>> = self.watches.iter().filter_map(Weak::upgrade).collect();
        for watch in &watches {
            let Some(spent) = watch.look(passed.min(MOST_BETWEEN)) else { continue };
            // One that hung before the last was noticed hangs for the same reason.
            let began = now.checked_sub(spent).unwrap_or(now);
            if watch.on_card() && self.noticed.last().is_none_or(|&last| began > last) {
                self.noticed.push(now);
            }
        }
        self.stuck = watches.iter().filter(|watch| watch.hangs() && watch.on_card()).count();
        watches.into_iter().filter(|watch| watch.hangs() && !watch.was_left()).collect()
    }

    /// Whether there's no thread to look at.
    pub fn is_idle(&self) -> bool {
        self.watches.iter().all(|watch| watch.strong_count() == 0)
    }

    /// Whether decoders may use the graphics cards: not after two hangs in a
    /// short time, nor while too many threads still hang there.
    pub fn cards_decode(&self, now: Instant) -> bool {
        let lately = self.noticed.iter().filter(|&&at| now.saturating_duration_since(at) < FORGOTTEN_AFTER);
        lately.count() < 2 && self.stuck < MOST_STUCK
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

    /// The app's list, looked at every second.
    struct Pc {
        hangs: Hangs,
        now: Instant,
    }

    impl Pc {
        fn new() -> Pc {
            Pc { hangs: Hangs::new(), now: Instant::now() }
        }

        fn thread(&mut self) -> Arc<Watch> {
            let watch = Arc::new(Watch::default());
            self.hangs.add(&watch);
            watch
        }

        fn wait(&mut self, seconds: u64) {
            for _ in 0..seconds {
                self.now += LOOK_EVERY;
                self.hangs.look(self.now);
            }
        }

        /// A new decoder on a card that hangs for good.
        fn hangs_for_good(&mut self) -> Arc<Watch> {
            let watch = self.thread();
            std::mem::forget(watch.doing(true));
            self.wait(7);
            assert!(watch.hangs());
            watch.leave();
            watch
        }

        fn cards(&self) -> bool {
            self.hangs.cards_decode(self.now)
        }
    }

    #[test]
    fn a_decoder_hangs_once_one_thing_takes_too_long() {
        let mut pc = Pc::new();
        let watch = pc.thread();
        pc.wait(3600);
        assert!(!watch.hangs() && !watch.is_slow(), "waiting for packets isn't hanging");
        let doing = watch.doing(true);
        pc.wait(5);
        assert!(watch.is_slow() && !watch.hangs());
        pc.wait(2);
        assert!(watch.hangs());
        drop(doing);
        assert!(!watch.hangs() && !watch.is_slow(), "it went on after all");
        // Each packet has its own time.
        for _ in 0..10 {
            let _doing = watch.doing(true);
            pc.wait(4);
            assert!(!watch.hangs());
        }
    }

    #[test]
    fn making_a_decoder_may_take_longer_also_in_the_middle_of_a_packet() {
        let mut pc = Pc::new();
        let watch = pc.thread();
        for in_a_packet in [false, true] {
            let _doing = if in_a_packet { watch.doing(true) } else { watch.starting(true) };
            pc.wait(if in_a_packet { 4 } else { 0 });
            watch.makes_decoder(true);
            pc.wait(15);
            assert!(!watch.hangs());
            pc.wait(2);
            assert!(watch.hangs());
        }
    }

    #[test]
    fn a_pc_that_slept_in_the_middle_of_a_picture_isnt_a_hang() {
        let mut pc = Pc::new();
        let watch = pc.thread();
        let _doing = watch.doing(true);
        pc.wait(2);
        pc.now += Duration::from_secs(8 * 3600);
        assert!(pc.hangs.look(pc.now).is_empty());
        assert!(!watch.hangs() && pc.cards());
    }

    #[test]
    fn stalls_hours_apart_leave_the_cards_on() {
        let mut pc = Pc::new();
        for _ in 0..5 {
            let watch = pc.thread();
            let doing = watch.doing(true);
            pc.wait(7);
            assert!(watch.hangs() && pc.cards());
            drop(doing);
            pc.wait(3600);
        }
    }

    #[test]
    fn two_hangs_in_a_short_time_go_to_the_processor_whatever_the_stream() {
        let mut pc = Pc::new();
        pc.hangs_for_good();
        assert!(pc.cards(), "one more try");
        pc.wait(60);
        pc.hangs_for_good();
        assert!(!pc.cards());
        pc.wait(FORGOTTEN_AFTER.as_secs());
        assert!(pc.cards(), "tried again later");
    }

    #[test]
    fn windows_that_hang_together_count_once() {
        let mut pc = Pc::new();
        let windows: Vec<_> = (0..3).map(|_| pc.thread()).collect();
        let _first = windows[0].doing(true);
        pc.wait(2);
        let _others = (windows[1].doing(true), windows[2].starting(true));
        pc.wait(20);
        assert!(windows.iter().all(|w| w.hangs()));
        assert!(pc.cards());
    }

    #[test]
    fn threads_that_hang_dont_pile_up() {
        let mut pc = Pc::new();
        let mut stuck = Vec::new();
        while pc.cards() {
            assert!(stuck.len() < MOST_STUCK, "no end to them");
            stuck.push(pc.hangs_for_good());
            pc.wait(3600);
        }
        assert_eq!(stuck.len(), MOST_STUCK);
        pc.wait(24 * 3600);
        assert!(!pc.cards(), "they still hang");
        // The driver came back, and one of them ended.
        stuck[0].now_at(None);
        pc.wait(1);
        assert!(pc.cards());
    }

    #[test]
    fn a_thread_nobody_feeds_any_more_still_counts() {
        let mut pc = Pc::new();
        let theirs = pc.thread();
        std::mem::forget(theirs.doing(true));
        // Its window closes after 3 seconds: only the thread holds the watch.
        pc.wait(3);
        assert!(!theirs.hangs());
        pc.wait(4);
        assert_eq!((pc.hangs.noticed.len(), pc.hangs.stuck), (1, 1));
        drop(theirs);
        pc.wait(1);
        assert!(pc.hangs.is_idle() && pc.hangs.stuck == 0);
    }

    #[test]
    fn the_processor_has_a_minute_and_doesnt_count_against_the_cards() {
        let mut pc = Pc::new();
        let watch = pc.thread();
        let _doing = watch.doing(false);
        pc.wait(60);
        assert!(!watch.hangs() && watch.is_slow());
        pc.wait(2);
        assert!(watch.hangs() && !watch.on_card());
        assert_eq!((pc.hangs.noticed.len(), pc.hangs.stuck), (0, 0));
    }

    #[test]
    fn a_decoder_made_with_the_cards_off_is_the_last_one() {
        let watch = Watch::default();
        let _doing = watch.doing(true);
        assert!(watch.another_may_help(), "the processor comes next");
        // Made with the cards off, on a card all the same (a Mac, FFmpeg 9).
        watch.last_try(true);
        let _doing = watch.doing(true);
        assert!(!watch.another_may_help());
        // The cards are on again: a stall hours later doesn't end the stream.
        watch.last_try(false);
        assert!(watch.another_may_help());
        let _doing = watch.doing(false);
        assert!(!watch.another_may_help(), "on the processor");
    }

    #[test]
    fn who_feeds_it_is_told_until_the_thread_is_left() {
        let told = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = told.clone();
        let mut pc = Pc::new();
        let watch = Arc::new(Watch::new(move |watch| {
            // Busy the first time.
            if count.fetch_add(1, Ordering::Relaxed) == 1 {
                watch.leave();
            }
        }));
        pc.hangs.add(&watch);
        let _doing = watch.doing(true);
        for _ in 0..20 {
            pc.now += LOOK_EVERY;
            pc.hangs.look(pc.now).iter().for_each(|watch| watch.tell());
        }
        assert_eq!(told.load(Ordering::Relaxed), 2);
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
