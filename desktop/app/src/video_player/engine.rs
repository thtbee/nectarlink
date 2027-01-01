// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Plays what a [`Source`] decodes: one thread takes pictures and sound out of
//! it a little ahead, another shows and plays them on time. The clock is this
//! computer's; sound goes out as much earlier as its way to the speakers takes.
//! When either runs dry the clock stops until enough is there again.

use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use super::{Control, Facts, Failure, Phase, Report, slow::Slow};

/// A video file that's open. Used by one thread only.
pub(crate) trait Source {
    type Picture: Send + 'static;

    fn facts(&self) -> Facts;
    /// The next picture and its time in microseconds; `None` at the end.
    fn picture(&mut self) -> Result<Option<(i64, Self::Picture)>, Failure>;
    /// The next piece of sound and its time; `None` at the end.
    fn sound(&mut self) -> Result<Option<(i64, Vec<i16>)>, Failure>;
    /// Goes on from the last place before `to_us` pictures can start at.
    fn seek(&mut self, to_us: i64) -> Result<(), Failure>;
}

/// Where pictures are shown.
pub(crate) trait Screen<P> {
    fn show(&mut self, picture: &P);
}

/// Where sound is played, until dropped.
pub(crate) trait Speaker {
    fn play(&self, pcm: Vec<u8>);
}

/// Opens a speaker for this many samples a second and channels.
pub(crate) type OpenSpeaker = Box<dyn Fn(u32, u16) -> Option<Box<dyn Speaker>> + Send>;

/// What the engine needs from outside.
pub(crate) struct Outside {
    pub speaker: OpenSpeaker,
    /// How long sound takes from [`Speaker::play`] to the ear.
    pub sound_delay: Duration,
    /// Whether enough of the file came to play on after it ran dry.
    pub has_enough: Box<dyn Fn() -> bool + Send>,
    /// Keeps the screen on while a video plays. Called on the thread that shows.
    pub keep_awake: Box<dyn Fn(bool) + Send>,
    pub report: Box<dyn Fn(Report) + Send>,
}

/// Decoded pictures kept waiting, at most: a decoder has only so many.
const PICTURES: usize = 3;
/// Decoded sound kept waiting.
const SOUND_US: i64 = 500_000;
/// How much sound there is before it plays.
const SOUND_FIRST_US: i64 = 150_000;
/// A picture this late means there is none to show.
const DRY_US: i64 = 300_000;
/// The longest it waits before it looks at the clock again.
const TICK: Duration = Duration::from_millis(50);
/// Not having looked for this long while it played means the PC slept, or
/// everything stood still: none of that time counts. After a shorter stall it
/// goes on where the clock is.
const AWAY: Duration = Duration::from_secs(2);
/// How often the position is told while it plays.
const REPORT_EVERY: Duration = Duration::from_millis(100);

struct State<P> {
    facts: Option<Facts>,
    pictures: VecDeque<(i64, P)>,
    sound: VecDeque<(i64, Vec<i16>)>,
    pictures_end: bool,
    sound_end: bool,
    failure: Option<Failure>,
    /// Where to go, for the decoder; taken once it's on its way.
    seek: Option<i64>,
    /// Where the last jump went, and how many there were.
    from: i64,
    jumps: u64,
    playing: bool,
    /// How loud, 0 to 1.
    volume: f32,
    closing: bool,
    /// Counts what others did to this, so the thread that shows never sleeps
    /// through any of it.
    news: u64,
}

struct Shared<P> {
    state: Mutex<State<P>>,
    changed: Condvar,
}

impl<P> Shared<P> {
    fn lock(&self) -> MutexGuard<'_, State<P>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State<P>>) -> MutexGuard<'a, State<P>> {
        self.changed.wait(state).unwrap_or_else(|e| e.into_inner())
    }
}

/// A video playing on threads of its own.
pub(crate) struct Engine<P> {
    shared: Arc<Shared<P>>,
    threads: Vec<JoinHandle<()>>,
}

impl<P: Send + 'static> Engine<P> {
    /// Opens a video and plays it from `from_us`. `source` is made on the
    /// thread that decodes and `screen` on the one that shows.
    pub(crate) fn start<S, W>(
        source: impl FnOnce() -> Result<S, Failure> + Send + 'static,
        screen: impl FnOnce() -> W + Send + 'static,
        outside: Outside,
        from_us: i64,
        volume: f32,
    ) -> std::io::Result<Engine<P>>
    where
        S: Source<Picture = P>,
        W: Screen<P>,
    {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                facts: None,
                pictures: VecDeque::new(),
                sound: VecDeque::new(),
                pictures_end: false,
                sound_end: false,
                failure: None,
                seek: (from_us > 0).then_some(from_us),
                from: from_us.max(0),
                jumps: 0,
                playing: true,
                volume,
                closing: false,
                news: 0,
            }),
            changed: Condvar::new(),
        });
        let decode = {
            let shared = shared.clone();
            std::thread::Builder::new().name("video-decoder".into()).spawn(move || {
                decode(&shared, source);
            })?
        };
        let mut engine = Engine { shared: shared.clone(), threads: vec![decode] };
        let show = std::thread::Builder::new()
            .name("video-player".into())
            .spawn(move || Player::new(&outside, screen()).run(&shared));
        match show {
            Ok(thread) => engine.threads.push(thread),
            Err(e) => {
                let _ = Box::new(engine).close();
                return Err(e);
            }
        }
        Ok(engine)
    }
}

impl<P: Send + 'static> Control for Engine<P> {
    fn set_playing(&self, playing: bool) {
        let mut state = self.shared.lock();
        state.playing = playing;
        state.news += 1;
        drop(state);
        self.shared.changed.notify_all();
    }

    fn seek(&self, to_us: i64) {
        let mut state = self.shared.lock();
        let end = state.facts.map_or(i64::MAX, |facts| facts.duration_us);
        let to = to_us.clamp(0, end.max(0));
        state.seek = Some(to);
        state.from = to;
        state.jumps += 1;
        state.news += 1;
        state.pictures.clear();
        state.sound.clear();
        state.pictures_end = false;
        state.sound_end = false;
        drop(state);
        self.shared.changed.notify_all();
    }

    fn set_volume(&self, volume: f32) {
        self.shared.lock().volume = volume;
    }

    fn close(mut self: Box<Self>) -> Vec<JoinHandle<()>> {
        let mut state = self.shared.lock();
        state.closing = true;
        state.news += 1;
        state.pictures.clear();
        state.sound.clear();
        drop(state);
        self.shared.changed.notify_all();
        std::mem::take(&mut self.threads)
    }
}

/// How long `pcm` plays.
fn length_us(samples: usize, (rate, channels): (u32, u16)) -> i64 {
    samples as i64 / i64::from(channels.max(1)) * 1_000_000 / i64::from(rate.max(1))
}

fn sound_waiting<P>(state: &State<P>, format: (u32, u16)) -> i64 {
    state.sound.iter().map(|(_, pcm)| length_us(pcm.len(), format)).sum()
}

enum Job {
    Seek(i64),
    Picture,
    Sound,
}

/// The decoding thread: keeps a few pictures and some sound waiting.
fn decode<S: Source>(shared: &Shared<S::Picture>, open: impl FnOnce() -> Result<S, Failure>) {
    let mut source = match open() {
        Ok(source) => source,
        Err(failure) => {
            let mut state = shared.lock();
            state.failure = Some(failure);
            state.news += 1;
            drop(state);
            shared.changed.notify_all();
            return;
        }
    };
    let facts = source.facts();
    {
        let mut state = shared.lock();
        state.facts = Some(facts);
        // Tried again after it got shorter on the phone: a place it no longer has is its end,
        // and like one that ended it starts over.
        if facts.duration_us > 0 && state.seek.is_some_and(|to| to >= facts.duration_us) {
            state.seek = None;
            state.from = 0;
            state.jumps += 1;
        }
        state.pictures_end = facts.size.is_none();
        state.sound_end = facts.sound.is_none();
        state.news += 1;
    }
    shared.changed.notify_all();
    // After a jump: what comes before this isn't shown, but for the last
    // picture, which is the one on screen at that moment.
    let mut from = 0;
    let mut before = None;
    loop {
        let (jumps, job) = {
            let mut state = shared.lock();
            loop {
                if state.closing {
                    return;
                }
                if let Some(to) = state.seek.take() {
                    state.failure = None;
                    state.pictures_end = facts.size.is_none();
                    state.sound_end = facts.sound.is_none();
                    break (state.jumps, Job::Seek(to));
                }
                if state.failure.is_none() {
                    if let Some(format) = facts.sound
                        && !state.sound_end
                        && sound_waiting(&state, format) < SOUND_US
                    {
                        break (state.jumps, Job::Sound);
                    }
                    if !state.pictures_end && state.pictures.len() < PICTURES {
                        break (state.jumps, Job::Picture);
                    }
                }
                state = shared.wait(state);
            }
        };
        let mut pictures = Vec::new();
        let mut sound = None;
        let (mut pictures_end, mut sound_end) = (false, false);
        let result = match job {
            Job::Seek(to) => {
                from = to;
                before = None;
                source.seek(to)
            }
            Job::Picture => source.picture().map(|picture| match picture {
                Some((at, picture)) if at < from => before = Some((from, picture)),
                Some((at, picture)) => {
                    pictures.extend(before.take().filter(|_| at > from));
                    pictures.push((at, picture));
                }
                None => {
                    pictures.extend(before.take());
                    pictures_end = true;
                }
            }),
            Job::Sound => source.sound().map(|piece| match piece {
                Some((at, pcm)) => sound = trimmed(at, pcm, from, facts.sound.unwrap_or((48_000, 2))),
                None => sound_end = true,
            }),
        };
        {
            let mut state = shared.lock();
            // A jump since: none of this is wanted any more.
            if state.jumps != jumps {
                continue;
            }
            state.pictures.extend(pictures);
            state.sound.extend(sound);
            state.pictures_end |= pictures_end;
            state.sound_end |= sound_end;
            if let Err(failure) = result {
                state.failure = Some(failure);
            }
            state.news += 1;
        }
        shared.changed.notify_all();
    }
}

/// A piece of sound without what comes before `from`; `None` when all does.
fn trimmed(at: i64, mut pcm: Vec<i16>, from: i64, format: (u32, u16)) -> Option<(i64, Vec<i16>)> {
    if at >= from {
        return Some((at, pcm));
    }
    if at + length_us(pcm.len(), format) <= from {
        return None;
    }
    let frames = (from - at) * i64::from(format.0) / 1_000_000;
    pcm.drain(..(frames as usize * usize::from(format.1)).min(pcm.len()));
    (!pcm.is_empty()).then_some((from, pcm))
}

/// The video's clock: runs, stands still, or runs from a moment to come.
#[derive(Debug, Clone, Copy)]
struct Clock {
    at: i64,
    since: Option<Instant>,
}

impl Clock {
    fn now(&self, now: Instant) -> i64 {
        self.at + self.since.map_or(0, |since| now.saturating_duration_since(since).as_micros() as i64)
    }

    /// Runs from `lead` from now.
    fn start(&mut self, now: Instant, lead: Duration) {
        self.since.get_or_insert(now + lead);
    }

    fn stop(&mut self, now: Instant) {
        self.at = self.now(now);
        self.since = None;
    }
}

/// The thread that shows and plays.
struct Player<'a, W> {
    outside: &'a Outside,
    screen: W,
    speaker: Option<Box<dyn Speaker>>,
    /// There was none to open: not tried again until it starts anew.
    no_speaker: bool,
    clock: Clock,
    jumps: u64,
    /// Nothing was shown yet since it was opened or jumped.
    fresh: bool,
    /// A picture was shown since it was opened.
    any_shown: bool,
    /// Enough is waiting to play.
    ready: bool,
    /// It ran dry: more than the first bit is needed this time.
    dry: bool,
    slow: Slow,
    /// The time of the last picture shown, and of the end of the sound played.
    shown: i64,
    played: i64,
    awake: bool,
    /// The last turn.
    looked: Option<Instant>,
    told: Option<(Instant, Report)>,
}

/// What to do once the lock is let go.
struct Turn<P> {
    picture: Option<P>,
    sound: Vec<Vec<u8>>,
    phase: Phase,
    /// How long until something is due; `None` waits to be told.
    next: Option<Duration>,
}

impl<'a, W> Player<'a, W> {
    fn new(outside: &'a Outside, screen: W) -> Self {
        Player {
            outside,
            screen,
            speaker: None,
            no_speaker: false,
            clock: Clock { at: 0, since: None },
            jumps: u64::MAX,
            fresh: true,
            any_shown: false,
            ready: false,
            dry: false,
            slow: Slow::default(),
            shown: 0,
            played: 0,
            awake: false,
            looked: None,
            told: None,
        }
    }

    fn run<P>(mut self, shared: &Shared<P>)
    where
        W: Screen<P>,
    {
        loop {
            let (turn, facts, news) = {
                let mut state = shared.lock();
                if state.closing {
                    drop(state);
                    self.stay_awake(false);
                    return;
                }
                let turn = self.turn(&mut state, Instant::now());
                (turn, state.facts, state.news)
            };
            // Room for the decoder.
            shared.changed.notify_all();
            if let Some(picture) = &turn.picture {
                self.screen.show(picture);
            }
            // Decoded pictures go back to the decoder before this waits.
            drop(turn.picture);
            if let Some(speaker) = &self.speaker {
                for pcm in turn.sound {
                    speaker.play(pcm);
                }
            }
            self.tell(turn.phase, facts);
            let state = shared.lock();
            if state.news != news {
                continue;
            }
            match turn.next {
                None => drop(shared.wait(state)),
                Some(wait) => {
                    drop(shared.changed.wait_timeout(state, wait).unwrap_or_else(|e| e.into_inner()));
                }
            }
        }
    }

    /// Looks at what's waiting and at the clock.
    fn turn<P>(&mut self, state: &mut State<P>, now: Instant) -> Turn<P> {
        let mut turn = Turn { picture: None, sound: Vec::new(), phase: Phase::Opening, next: None };
        let looked = self.looked.replace(now);
        if self.clock.since.is_some()
            && let Some(looked) = looked.filter(|looked| now.saturating_duration_since(*looked) > AWAY)
        {
            // Windows' clock goes on while the PC sleeps.
            self.clock.stop(looked);
            self.speaker = None;
            self.no_speaker = false;
        }
        if state.jumps != self.jumps {
            self.jumps = state.jumps;
            self.clock = Clock { at: state.from, since: None };
            (self.fresh, self.ready, self.dry) = (true, false, false);
            (self.shown, self.played) = (state.from, state.from);
            self.slow.jumped();
            self.speaker = None;
            self.no_speaker = false;
        }
        // What came plays to its end first, but sound alone isn't the start of a video.
        let never_shown = !self.any_shown && !state.pictures_end;
        if let Some(failure) = state.failure
            && state.pictures.is_empty()
            && (state.sound.is_empty() || never_shown)
        {
            self.clock.stop(now);
            self.speaker = None;
            turn.phase = Phase::Failed(failure);
            return turn;
        }
        let Some(facts) = state.facts else { return turn };

        // The first picture shows at once, also while paused.
        if self.fresh
            && let Some((at, picture)) = state.pictures.pop_front()
        {
            (self.fresh, self.any_shown) = (false, true);
            self.shown = at;
            turn.picture = Some(picture);
        }
        if !self.ready {
            self.ready = self.is_ready(state, facts);
            self.dry &= !self.ready;
        }
        if !self.ready || !state.playing {
            if self.clock.since.is_some() {
                self.clock.stop(now);
                // What's on its way to the ear would play into the pause.
                self.speaker = None;
                self.no_speaker = false;
            }
            turn.phase = match (self.ready, state.playing) {
                (false, true) => Phase::Waiting,
                _ => Phase::Paused,
            };
            turn.next = (!self.ready).then_some(REPORT_EVERY);
            return turn;
        }

        // Sound that starts anew takes a while to the ear: the picture waits for it.
        let starts_sound = self.clock.since.is_none() && !state.sound.is_empty();
        self.clock.start(now, if starts_sound { self.outside.sound_delay } else { Duration::ZERO });
        let at = self.clock.now(now);
        while let Some((due, _)) = state.pictures.front()
            && *due <= at
        {
            // Several due at once (slow motion, a slow PC): the last counts.
            if let Some((due, picture)) = state.pictures.pop_front() {
                self.shown = due;
                turn.picture = Some(picture);
            }
        }
        if let Some(format) = facts.sound {
            self.take_sound(state, format, at, &mut turn.sound);
        }

        let nothing_more =
            state.pictures_end && state.sound_end && state.pictures.is_empty() && state.sound.is_empty();
        if nothing_more && at >= self.shown.max(self.played) {
            self.clock.stop(now);
            self.speaker = None;
            state.playing = false;
            turn.phase = Phase::Ended;
            return turn;
        }
        let no_picture = !state.pictures_end && state.pictures.is_empty() && at > self.shown + DRY_US;
        let no_sound = !state.sound_end && state.sound.is_empty() && at > self.played;
        if (no_picture || no_sound) && state.failure.is_none() {
            self.clock.stop(now);
            self.speaker = None;
            (self.ready, self.dry) = (false, true);
            turn.phase = Phase::Waiting;
            turn.next = Some(REPORT_EVERY);
            return turn;
        }
        turn.phase = Phase::Playing;
        let lead = self.outside.sound_delay.as_micros() as i64;
        let picture_due = state.pictures.front().map(|(due, _)| due - at);
        let sound_due = state.sound.front().map(|(due, _)| due - lead - at);
        let due = picture_due.into_iter().chain(sound_due).min().unwrap_or(i64::MAX);
        turn.next = Some(Duration::from_micros(due.clamp(1_000, TICK.as_micros() as i64) as u64));
        turn
    }

    fn is_ready<P>(&self, state: &State<P>, facts: Facts) -> bool {
        // The first picture was taken out already.
        let picture = state.pictures_end || !self.fresh && !state.pictures.is_empty();
        let sound = match facts.sound {
            Some(format) if !state.sound_end => {
                let need = if self.dry { SOUND_US } else { SOUND_FIRST_US };
                sound_waiting(state, format) >= need
            }
            _ => true,
        };
        let failed = state.failure.is_some();
        failed || picture && sound && (!self.dry || (self.outside.has_enough)())
    }

    /// The sound due by the time it reaches the ear.
    fn take_sound<P>(&mut self, state: &mut State<P>, format: (u32, u16), at: i64, out: &mut Vec<Vec<u8>>) {
        if self.speaker.is_none() && !self.no_speaker {
            self.speaker = (self.outside.speaker)(format.0, format.1);
            self.no_speaker = self.speaker.is_none();
        }
        let until = at + self.outside.sound_delay.as_micros() as i64;
        while state.sound.front().is_some_and(|(due, _)| *due <= until) {
            let Some((due, pcm)) = state.sound.pop_front() else { break };
            self.played = due + length_us(pcm.len(), format);
            // Too late to hear: it would push everything after it back.
            if self.played < at {
                continue;
            }
            // Ears hear loudness in ratios: squared, half way is half as loud.
            let gain = state.volume * state.volume;
            out.push(pcm.iter().flat_map(|v| ((f32::from(*v) * gain) as i16).to_le_bytes()).collect());
        }
    }

    fn stay_awake(&mut self, awake: bool) {
        if self.awake != awake {
            self.awake = awake;
            (self.outside.keep_awake)(awake);
        }
    }

    /// Tells what changed, or where it is once in a while.
    fn tell(&mut self, phase: Phase, facts: Option<Facts>) {
        self.stay_awake(matches!(phase, Phase::Playing | Phase::Waiting));
        let now = Instant::now();
        let slow = self.slow.tell(phase, now);
        let duration_us = facts.map_or(0, |facts| facts.duration_us);
        let position_us = match phase {
            Phase::Ended => duration_us,
            _ => self.clock.now(now).min(duration_us.max(self.clock.at)),
        };
        let report = Report { phase, position_us, facts, slow };
        let same = self.told.as_ref().is_some_and(|(at, told)| {
            let news = (told.phase, told.facts, told.slow) != (report.phase, report.facts, report.slow);
            let moved = told.position_us != report.position_us;
            !news && (!moved || now.duration_since(*at) < REPORT_EVERY && phase == Phase::Playing)
        });
        if !same {
            (self.outside.report)(report);
            self.told = Some((now, report));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel},
    };

    use super::*;

    const RATE: u32 = 48_000;

    /// A made-up video: a picture every 40 ms that is its own number, and
    /// sound in pieces of 20 ms.
    struct Made {
        pictures: i64,
        next_picture: i64,
        next_sound: i64,
        /// Pictures only come while this is on.
        flows: Arc<AtomicBool>,
        breaks_at: Option<i64>,
        dropped: Sender<&'static str>,
    }

    impl Drop for Made {
        fn drop(&mut self) {
            let _ = self.dropped.send("source");
        }
    }

    const PICTURE_US: i64 = 40_000;
    const PIECE_US: i64 = 20_000;

    impl Source for Made {
        type Picture = i64;

        fn facts(&self) -> Facts {
            Facts {
                duration_us: self.pictures * PICTURE_US,
                turns: 0,
                size: Some((2, 2)),
                sound: Some((RATE, 2)),
            }
        }

        fn picture(&mut self) -> Result<Option<(i64, i64)>, Failure> {
            while !self.flows.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
            let n = self.next_picture;
            if self.breaks_at == Some(n) {
                return Err(Failure::Offline);
            }
            if n >= self.pictures {
                return Ok(None);
            }
            self.next_picture += 1;
            Ok(Some((n * PICTURE_US, n)))
        }

        fn sound(&mut self) -> Result<Option<(i64, Vec<i16>)>, Failure> {
            let n = self.next_sound;
            if n * PIECE_US >= self.pictures * PICTURE_US {
                return Ok(None);
            }
            self.next_sound += 1;
            Ok(Some((n * PIECE_US, vec![1000; (RATE as i64 * PIECE_US / 1_000_000) as usize * 2])))
        }

        fn seek(&mut self, to_us: i64) -> Result<(), Failure> {
            // Pictures can start every 10.
            self.next_picture = to_us / PICTURE_US / 10 * 10;
            self.next_sound = self.next_picture * PICTURE_US / PIECE_US;
            Ok(())
        }
    }

    struct Wall(Sender<(Instant, i64)>);

    impl Screen<i64> for Wall {
        fn show(&mut self, picture: &i64) {
            let _ = self.0.send((Instant::now(), *picture));
        }
    }

    struct Ear(Sender<i16>);

    impl Speaker for Ear {
        fn play(&self, pcm: Vec<u8>) {
            let _ = self.0.send(i16::from_le_bytes([pcm[0], pcm[1]]));
        }
    }

    struct Test {
        engine: Option<Box<Engine<i64>>>,
        pictures: Receiver<(Instant, i64)>,
        sound: Receiver<i16>,
        reports: Receiver<Report>,
        flows: Arc<AtomicBool>,
        enough: Arc<AtomicBool>,
        dropped: Receiver<&'static str>,
    }

    fn play(pictures: i64, breaks_at: Option<i64>, from_us: i64) -> Test {
        let (shown, pictures_in) = channel();
        let (heard, sound) = channel();
        let (told, reports) = channel();
        let (gone, dropped) = channel();
        let flows = Arc::new(AtomicBool::new(true));
        let enough = Arc::new(AtomicBool::new(true));
        let made =
            Made { pictures, next_picture: 0, next_sound: 0, flows: flows.clone(), breaks_at, dropped: gone };
        let outside = Outside {
            speaker: Box::new(move |rate, channels| {
                assert_eq!((rate, channels), (RATE, 2));
                Some(Box::new(Ear(heard.clone())))
            }),
            sound_delay: Duration::from_millis(60),
            has_enough: Box::new({
                let enough = enough.clone();
                move || enough.load(Ordering::SeqCst)
            }),
            keep_awake: Box::new(|_| {}),
            report: Box::new(move |report| {
                let _ = told.send(report);
            }),
        };
        let engine = Engine::start(move || Ok(made), move || Wall(shown), outside, from_us, 1.0).unwrap();
        Test { engine: Some(Box::new(engine)), pictures: pictures_in, sound, reports, flows, enough, dropped }
    }

    impl Test {
        fn engine(&self) -> &Engine<i64> {
            self.engine.as_ref().unwrap()
        }

        /// The next report in this phase.
        fn wait_for(&self, phase: Phase) -> Report {
            let until = Instant::now() + Duration::from_secs(20);
            while let Ok(report) = self.reports.recv_timeout(until.saturating_duration_since(Instant::now()))
            {
                if report.phase == phase {
                    return report;
                }
            }
            panic!("never {phase:?}");
        }

        fn close(&mut self) {
            for thread in self.engine.take().unwrap().close() {
                thread.join().unwrap();
            }
            assert_eq!(self.dropped.recv_timeout(Duration::from_secs(5)), Ok("source"));
        }
    }

    #[test]
    fn it_plays_in_order_on_time_to_the_end() {
        let mut test = play(25, None, 0);
        test.wait_for(Phase::Playing);
        let end = test.wait_for(Phase::Ended);
        assert_eq!(end.position_us, 1_000_000);
        let shown: Vec<_> = test.pictures.try_iter().collect();
        assert_eq!(shown[0].1, 0);
        assert_eq!(shown.last().unwrap().1, 24);
        assert!(shown.windows(2).all(|two| two[0].1 < two[1].1), "never back");
        // A second of video takes a second: a slow machine only makes it longer.
        let took = shown.last().unwrap().0 - shown[0].0;
        assert!(took >= Duration::from_millis(900), "{took:?}");
        // How much of it depends on the machine: see the test below for that.
        assert!((1..=50).contains(&test.sound.try_iter().count()));
        test.close();
    }

    /// A second of video that's decoded already.
    fn decoded() -> State<i64> {
        State {
            facts: Some(Facts {
                duration_us: 1_000_000,
                turns: 0,
                size: Some((2, 2)),
                sound: Some((RATE, 2)),
            }),
            pictures: (0..25).map(|n| (n * PICTURE_US, n)).collect(),
            sound: (0..50).map(|n| (n * PIECE_US, vec![n as i16; 1920])).collect(),
            pictures_end: true,
            sound_end: true,
            failure: None,
            seek: None,
            from: 0,
            jumps: 0,
            playing: true,
            volume: 1.0,
            closing: false,
            news: 0,
        }
    }

    /// What came out and when, in milliseconds: pictures and pieces of sound
    /// by their numbers, and the end.
    struct Out {
        pictures: Vec<(u64, i64)>,
        sound: Vec<(u64, i16)>,
        ended: Option<u64>,
    }

    /// What comes out at each of these moments. The clock is moved by hand, so
    /// a busy machine changes nothing.
    fn at_moments(moments: impl Iterator<Item = u64>) -> Out {
        let outside = Outside {
            speaker: Box::new(|_, _| None),
            sound_delay: Duration::from_millis(60),
            has_enough: Box::new(|| true),
            keep_awake: Box::new(|_| {}),
            report: Box::new(|_| {}),
        };
        let mut state = decoded();
        let mut player = Player::new(&outside, ());
        let start = Instant::now();
        let mut out = Out { pictures: Vec::new(), sound: Vec::new(), ended: None };
        for ms in moments {
            let turn = player.turn(&mut state, start + Duration::from_millis(ms));
            out.pictures.extend(turn.picture.map(|picture| (ms, picture)));
            out.sound.extend(turn.sound.iter().map(|pcm| (ms, i16::from_le_bytes([pcm[0], pcm[1]]))));
            if turn.phase == Phase::Ended {
                out.ended = Some(ms);
                break;
            }
        }
        out
    }

    #[test]
    fn everything_comes_out_once_and_on_time() {
        let Out { pictures, sound, ended } = at_moments((0..200).map(|n| n * 10));
        // The first shows at once, and waits as long as the sound's way to the ear takes.
        let late = |n: i64| if n == 0 { 0 } else { n as u64 * 40 + 60 };
        assert_eq!(pictures, (0..25).map(|n| (late(n), n)).collect::<Vec<_>>());
        // Sound goes out that much before its picture, the first of it to start with.
        let early = |n: i16| if n <= 3 { 0 } else { n as u64 * 20 };
        assert_eq!(sound, (0..50).map(|n| (early(n), n)).collect::<Vec<_>>());
        assert_eq!(ended, Some(1060));
    }

    #[test]
    fn after_a_stall_it_goes_on_where_the_clock_is() {
        let Out { pictures, sound, ended } = at_moments((0..=20).chain(70..200).map(|n| n * 10));
        // The clock is 60 ms behind. At 180 ms picture 3; half a second later 16, without
        // those between.
        let after: Vec<_> = pictures.iter().skip_while(|(ms, _)| *ms < 180).take(3).collect();
        assert_eq!(after, [&(180, 3), &(700, 16), &(740, 17)]);
        // Sound up to 200 ms was out; what ended before 640 is too late.
        assert!(sound.iter().any(|(ms, n)| (*ms, *n) == (200, 10)));
        assert_eq!(sound.iter().find(|(ms, _)| *ms == 700), Some(&(700, 31)));
        assert!(sound.windows(2).all(|two| two[0].1 < two[1].1));
        assert_eq!(ended, Some(1060));
    }

    #[test]
    fn after_the_pc_slept_it_goes_on_where_it_was() {
        const HOUR: u64 = 3_600_000;
        let slept = HOUR / 10;
        let Out { pictures, sound, ended } = at_moments((0..=20).chain(slept..slept + 200).map(|n| n * 10));
        let numbers: Vec<_> = pictures.iter().map(|(_, n)| *n).collect();
        assert_eq!(numbers, (0..25).collect::<Vec<_>>(), "none is skipped");
        assert!(sound.windows(2).all(|two| two[0].1 + 1 == two[1].1), "nor any sound");
        assert_eq!(pictures.iter().find(|(ms, _)| *ms >= HOUR).map(|(_, n)| *n), Some(4));
        // 140 ms were over, and starting takes the sound's 60 ms again.
        assert_eq!(ended, Some(HOUR + 920));
    }

    #[test]
    fn a_pause_holds_the_picture_and_the_place() {
        let mut test = play(250, None, 0);
        test.wait_for(Phase::Playing);
        test.engine().set_playing(false);
        let paused = test.wait_for(Phase::Paused);
        let shown = test.pictures.try_iter().count();
        assert!(shown > 0);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(test.pictures.try_iter().count(), 0);
        assert!(test.reports.try_iter().next().is_none(), "nothing to tell while it's paused");
        // A jump while paused shows the picture there, and stays paused.
        test.engine().seek(4_010_000);
        let (_, picture) = test.pictures.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(picture, 100, "the one on screen at that moment");
        assert_eq!(test.wait_for(Phase::Paused).position_us, 4_010_000);
        assert!(paused.position_us < 4_010_000);
        test.engine().set_playing(true);
        test.wait_for(Phase::Playing);
        // The next one, or a little later where the machine stalled.
        let next = test.pictures.recv_timeout(Duration::from_secs(20)).unwrap().1;
        assert!((101..=125).contains(&next), "{next}");
        test.close();
    }

    #[test]
    fn running_dry_stops_the_clock_until_enough_came() {
        let mut test = play(250, None, 0);
        test.wait_for(Phase::Playing);
        test.enough.store(false, Ordering::SeqCst);
        test.flows.store(false, Ordering::SeqCst);
        let waiting = test.wait_for(Phase::Waiting);
        assert!(!waiting.slow);
        test.flows.store(true, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(300));
        assert!(test.reports.try_iter().all(|r| r.phase == Phase::Waiting), "not with so little");
        test.enough.store(true, Ordering::SeqCst);
        let on = test.wait_for(Phase::Playing);
        assert!(on.position_us - waiting.position_us < 200_000, "it goes on where it was");
        test.close();
    }

    #[test]
    fn running_dry_again_and_again_says_the_link_is_slow() {
        let mut test = play(2500, None, 0);
        for _ in 0..crate::video_player::slow::TIMES {
            test.wait_for(Phase::Playing);
            test.flows.store(false, Ordering::SeqCst);
            test.wait_for(Phase::Waiting);
            test.flows.store(true, Ordering::SeqCst);
        }
        assert!(test.wait_for(Phase::Playing).slow);
        test.close();
    }

    #[test]
    fn a_phone_that_goes_away_is_told_after_what_came_was_played() {
        let mut test = play(250, Some(20), 0);
        let failed = test.wait_for(Phase::Failed(Failure::Offline));
        assert!(failed.position_us > 500_000, "{failed:?}");
        test.close();
    }

    #[test]
    fn a_video_whose_first_picture_fails_ends_at_once_without_its_sound() {
        let mut test = play(250, Some(0), 0);
        let failed = test.wait_for(Phase::Failed(Failure::Offline));
        assert_eq!(failed.position_us, 0);
        test.close();
        assert_eq!(test.sound.try_iter().count(), 0);
    }

    #[test]
    fn sound_that_came_plays_out_in_an_audio_file_and_after_a_picture() {
        let outside = Outside {
            speaker: Box::new(|_, _| None),
            sound_delay: Duration::from_millis(60),
            has_enough: Box::new(|| true),
            keep_awake: Box::new(|_| {}),
            report: Box::new(|_| {}),
        };
        let now = Instant::now();
        // Only sound: its end isn't heard before what came is.
        let mut state = State { failure: Some(Failure::Offline), sound_end: false, ..decoded() };
        state.facts = state.facts.map(|facts| Facts { size: None, ..facts });
        state.pictures.clear();
        let turn = Player::new(&outside, ()).turn(&mut state, now);
        assert_eq!((turn.phase, turn.sound.is_empty()), (Phase::Playing, false));
        // One picture came: it shows, and its sound plays.
        let mut state =
            State { failure: Some(Failure::Offline), pictures_end: false, sound_end: false, ..decoded() };
        state.pictures.truncate(1);
        let mut player = Player::new(&outside, ());
        let turn = player.turn(&mut state, now);
        assert_eq!((turn.phase, turn.picture), (Phase::Playing, Some(0)));
        let turn = player.turn(&mut state, now + Duration::from_millis(100));
        assert_eq!((turn.phase, turn.sound.is_empty()), (Phase::Playing, false));
    }

    #[test]
    fn it_opens_at_a_place_and_starts_over_after_the_end() {
        let mut test = play(50, None, 1_900_000);
        assert_eq!(test.pictures.recv_timeout(Duration::from_secs(20)).unwrap().1, 47);
        test.wait_for(Phase::Ended);
        test.engine().seek(0);
        test.engine().set_playing(true);
        assert!(test.wait_for(Phase::Playing).position_us < 500_000);
        test.close();
    }

    #[test]
    fn a_video_thats_shorter_than_the_place_it_opens_at_starts_over() {
        for from_us in [5_000_000, 2_000_000] {
            let mut test = play(50, None, from_us);
            assert_eq!(test.pictures.recv_timeout(Duration::from_secs(20)).unwrap().1, 0, "{from_us}");
            assert!(test.wait_for(Phase::Playing).position_us < 1_900_000, "{from_us}");
            test.close();
        }
    }

    #[test]
    fn muted_sound_is_silent_and_half_is_a_quarter_of_the_signal() {
        let mut test = play(2500, None, 0);
        test.wait_for(Phase::Playing);
        assert_eq!(test.sound.recv().unwrap(), 1000);
        for (volume, signal) in [(0.5, 250), (0.0, 0)] {
            test.engine().set_volume(volume);
            let until = Instant::now() + Duration::from_secs(20);
            while test.sound.recv_timeout(Duration::from_secs(20)).unwrap() != signal {
                assert!(Instant::now() < until, "never {signal}");
            }
        }
        test.close();
    }

    #[test]
    fn sound_is_cut_where_a_jump_lands() {
        let format = (1000, 2);
        let pcm: Vec<i16> = (0..200).collect();
        assert_eq!(trimmed(0, pcm.clone(), 0, format), Some((0, pcm.clone())));
        // 100 ms of it, wanted from 40 ms on.
        assert_eq!(trimmed(0, pcm.clone(), 40_000, format), Some((40_000, pcm[80..].to_vec())));
        assert_eq!(trimmed(0, pcm, 100_000, format), None);
    }
}
