// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! When to feed and drain an asynchronous Media Foundation encoder, kept
//! apart from COM so it can be tested with scripted events and a made-up
//! clock.
//!
//! Hardware encoders (Intel, AMD, NVIDIA) are asynchronous MFTs. The client
//! may call `ProcessInput` once for each `METransformNeedInput` and
//! `ProcessOutput` once for each `METransformHaveOutput`, and nothing else:
//! a call without its event fails (`E_UNEXPECTED`). An encoder may want
//! several frames before its first output, and may answer an output event
//! with a stream change, which uses that event up.
//!
//! So a captured frame goes in only when the encoder asked for one (it's
//! live capture: a frame skipped is replaced by the next), and outputs are
//! collected as their events come. Instead of a deadline on each call, a
//! watchdog gives up on an encoder that took frames and gave nothing back,
//! or stopped asking for frames.

use std::time::{Duration, Instant};

/// Frames an encoder may take before its first output, and how long it may
/// take, before it counts as not working. Both must pass: a buffering
/// encoder answers by its 3rd to 5th frame, and the time leaves room for a
/// GPU busy for a moment, since a failure is remembered.
pub const START_INPUTS: u32 = 8;
pub const START_TIME: Duration = Duration::from_millis(1500);
/// However it keeps itself looking busy (empty outputs), an encoder that
/// took this many frames over this long without a real one doesn't work.
pub const START_GIVE_UP_INPUTS: u32 = 4 * START_INPUTS;
pub const START_GIVE_UP: Duration = Duration::from_secs(5);
/// How long an encoder may go without asking for a frame before its first
/// output. Some drivers take a moment to set up on the first frame.
pub const START_STARVED: Duration = Duration::from_millis(1500);
/// Once it works: how long it may stop asking for frames, take frames
/// without giving anything back, or hold every frame there is, before it's
/// rebuilt.
pub const RUNNING_STALL: Duration = Duration::from_secs(2);
/// Once it works: how long it may take frames and give back only empty
/// outputs before a keyframe is asked for. On a still screen an encoder may
/// skip every frame, and a keyframe it was asked for is one it can't skip.
pub const RUNNING_QUIET: Duration = Duration::from_secs(5);
/// How long after that request it may still give back only empty outputs
/// before it's rebuilt.
pub const QUIET_KEYFRAME_WAIT: Duration = Duration::from_secs(5);
/// Once it works: the longest it may give back only empty outputs, whether
/// a keyframe was asked for or not.
pub const RUNNING_EMPTY: Duration = Duration::from_secs(12);
/// How long after its first output the stream's first keyframe may take,
/// and after a change of the stream's parameters, the next one. Frames
/// before it are dropped, as the phone can't start from them.
pub const KEYFRAME_WAIT: Duration = Duration::from_secs(3);
/// How often a keyframe is asked for again while one is awaited: an
/// encoder may accept the request and then not act on it.
pub const KEYFRAME_ASK_AGAIN: Duration = Duration::from_millis(500);
/// How long an encoder that's going away may take to finish the frames it
/// has in hand (`MFT_MESSAGE_COMMAND_DRAIN` to `METransformDrainComplete`).
/// One that answers each frame at once is done in a frame or two.
pub const TEARDOWN_DRAIN: Duration = Duration::from_millis(500);
/// How long its last request for an event, when its answer is already on
/// the way, may take to come back once it's shut down.
pub const TEARDOWN_EVENT: Duration = Duration::from_millis(50);

/// An event from the encoder that the pump acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    NeedInput,
    HaveOutput,
    Other,
}

/// Which step of driving an encoder failed, as logged (`state=`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// It stopped asking for frames.
    NeedInputWait,
    /// It took frames and gave nothing back.
    OutputWait,
    ProcessInput,
    ProcessOutput,
    /// Taking the new output type after `MF_E_TRANSFORM_STREAM_CHANGE`.
    StreamChange,
    /// The encoder reported an error event (`MEError`).
    Event,
    /// It held every frame it was given, so none could go in.
    FramesHeld,
    /// It gave frames, but no keyframe for the stream to start from.
    KeyframeWait,
    /// It asked for frames and refused each one (`MF_E_NOTACCEPTING`).
    InputRefused,
}

impl Stage {
    pub fn as_str(self) -> &'static str {
        match self {
            Stage::NeedInputWait => "need_input_wait",
            Stage::OutputWait => "output_wait",
            Stage::ProcessInput => "process_input",
            Stage::ProcessOutput => "process_output",
            Stage::StreamChange => "stream_change",
            Stage::Event => "event_error",
            Stage::FramesHeld => "frames_held",
            Stage::KeyframeWait => "keyframe_wait",
            Stage::InputRefused => "input_refused",
        }
    }
}

/// What happened so far, for the log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub need_inputs: u32,
    pub have_outputs: u32,
    pub inputs: u32,
    pub outputs: u32,
    pub stream_changes: u32,
    /// Frames not fed: the encoder hadn't asked for one, refused it, or
    /// held every texture there is.
    pub skipped: u32,
    /// Outputs with nothing in them (a frame skipped on a still screen).
    pub empty_outputs: u32,
}

/// The pump's state for one encoder.
#[derive(Debug, Default)]
pub struct Pump {
    need_input: u32,
    have_output: u32,
    counts: Counts,
    first_input: Option<Instant>,
    first_output: Option<Instant>,
    /// The last output, or the first input before there was one.
    progress: Option<Instant>,
    inputs_since_output: u32,
    /// Since when a frame was ready and the encoder hadn't asked for one.
    starved_since: Option<Instant>,
    /// Since when no frame could be made: the encoder held every texture.
    held_since: Option<Instant>,
    /// Since when every frame it asked for was refused. Only a frame it
    /// takes clears this: each new request doesn't.
    refused_since: Option<Instant>,
    /// The last output with something in it, and the frames since.
    last_real_output: Option<Instant>,
    inputs_since_real: u32,
    /// A keyframe went out since the start or the stream's last change.
    keyframe_out: bool,
    /// Since when one has been awaited: from the first output after the
    /// start or the change.
    keyframe_wait: Option<Instant>,
    /// When a keyframe was last asked for, while one is awaited.
    keyframe_asked: Option<Instant>,
    /// When a keyframe was asked for because only empty outputs came, until
    /// a real one does.
    quiet_asked: Option<Instant>,
}

impl Pump {
    pub fn on_event(&mut self, event: Event) {
        match event {
            Event::NeedInput => {
                self.need_input += 1;
                self.counts.need_inputs += 1;
            }
            Event::HaveOutput => {
                self.have_output += 1;
                self.counts.have_outputs += 1;
            }
            Event::Other => {}
        }
    }

    /// Whether the encoder has asked for a frame that hasn't gone in yet.
    pub fn wants_input(&self) -> bool {
        self.need_input > 0
    }

    /// Whether a frame ready at `now` may go in. Uses up a request when it
    /// may; otherwise the frame is skipped.
    pub fn take_input(&mut self, now: Instant) -> bool {
        self.held_since = None;
        if self.need_input > 0 {
            self.need_input -= 1;
            self.starved_since = None;
            true
        } else {
            self.starved_since.get_or_insert(now);
            self.counts.skipped += 1;
            false
        }
    }

    /// The encoder refused a frame it had asked for (`MF_E_NOTACCEPTING`):
    /// the frame is skipped and that request is used up. Others it made
    /// still stand.
    pub fn input_refused(&mut self, now: Instant) {
        self.starved_since.get_or_insert(now);
        self.refused_since.get_or_insert(now);
        self.counts.skipped += 1;
    }

    /// No frame could be made at `now`: the encoder holds every texture.
    pub fn no_frame(&mut self, now: Instant) {
        self.held_since.get_or_insert(now);
        self.counts.skipped += 1;
    }

    /// A frame went in at `now`.
    pub fn fed(&mut self, now: Instant) {
        self.refused_since = None;
        self.counts.inputs += 1;
        self.first_input.get_or_insert(now);
        self.progress.get_or_insert(now);
        self.inputs_since_output += 1;
        self.inputs_since_real += 1;
    }

    /// Whether `ProcessOutput` may be called now. Uses up an output event.
    pub fn take_output(&mut self) -> bool {
        if self.have_output > 0 {
            self.have_output -= 1;
            true
        } else {
            false
        }
    }

    /// An encoded frame came out at `now`.
    pub fn output(&mut self, now: Instant) {
        self.counts.outputs += 1;
        self.first_output.get_or_insert(now);
        self.progress = Some(now);
        self.inputs_since_output = 0;
        self.last_real_output = Some(now);
        self.inputs_since_real = 0;
        self.quiet_asked = None;
        if !self.keyframe_out {
            self.keyframe_wait.get_or_insert(now);
        }
    }

    /// Whether the stream has its keyframe: frames before it are dropped.
    pub fn keyframe_out(&self) -> bool {
        self.keyframe_out
    }

    /// A keyframe went out.
    pub fn keyframe_sent(&mut self) {
        self.keyframe_out = true;
        self.keyframe_wait = None;
        self.keyframe_asked = None;
    }

    /// The stream's parameters changed: frames wait for a keyframe again.
    pub fn stream_restarted(&mut self) {
        self.keyframe_out = false;
        self.keyframe_wait = None;
    }

    /// Whether to ask for a keyframe at `now`: one is awaited and it wasn't
    /// asked for in the last [`KEYFRAME_ASK_AGAIN`].
    pub fn keyframe_due(&self, now: Instant) -> bool {
        !self.keyframe_out
            && self.keyframe_asked.is_none_or(|at| now.saturating_duration_since(at) >= KEYFRAME_ASK_AGAIN)
    }

    /// A keyframe was asked for at `now`.
    pub fn keyframe_asked(&mut self, now: Instant) {
        self.keyframe_asked = Some(now);
    }

    /// Whether to ask for a keyframe at `now` because it has given back only
    /// empty outputs for [`RUNNING_QUIET`]: once until a real one comes.
    pub fn quiet_keyframe_due(&self, now: Instant) -> bool {
        self.quiet_asked.is_none()
            && self.inputs_since_real >= START_INPUTS
            && self
                .last_real_output
                .is_some_and(|since| now.saturating_duration_since(since) >= RUNNING_QUIET)
    }

    /// A keyframe was asked for at `now` because only empty outputs came.
    pub fn quiet_keyframe_asked(&mut self, now: Instant) {
        self.quiet_asked = Some(now);
    }

    /// Makes the last real output `time` older: a test of a real encoder
    /// loop doesn't sit out [`RUNNING_QUIET`].
    #[cfg(test)]
    pub fn age_real_output(&mut self, time: Duration) {
        self.last_real_output = self.last_real_output.and_then(|at| at.checked_sub(time));
    }

    /// The same for the keyframe asked for because only empty outputs came,
    /// and [`QUIET_KEYFRAME_WAIT`].
    #[cfg(test)]
    pub fn age_quiet_request(&mut self, time: Duration) {
        self.quiet_asked = self.quiet_asked.and_then(|at| at.checked_sub(time));
    }

    /// An output came out with nothing in it at `now`: the encoder is
    /// working, though it hasn't started until a real one.
    pub fn empty_output(&mut self, now: Instant) {
        self.counts.empty_outputs += 1;
        self.progress = Some(now);
        self.inputs_since_output = 0;
    }

    /// The output event was used up by a stream change.
    pub fn stream_change(&mut self) {
        self.counts.stream_changes += 1;
    }

    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// Whether the encoder has given anything back yet.
    pub fn started(&self) -> bool {
        self.first_output.is_some()
    }

    /// How long the first output took from the first frame.
    pub fn time_to_first_output(&self) -> Option<Duration> {
        Some(self.first_output?.saturating_duration_since(self.first_input?))
    }

    /// Fails with the stage the encoder is stuck at, if it is.
    pub fn check(&self, now: Instant) -> Result<(), Stage> {
        let (starved_limit, output_limit) =
            if self.started() { (RUNNING_STALL, RUNNING_STALL) } else { (START_STARVED, START_TIME) };
        if self.starved_since.is_some_and(|since| now.saturating_duration_since(since) >= starved_limit) {
            return Err(Stage::NeedInputWait);
        }
        if self.held_since.is_some_and(|since| now.saturating_duration_since(since) >= starved_limit) {
            return Err(Stage::FramesHeld);
        }
        if self.refused_since.is_some_and(|since| now.saturating_duration_since(since) >= output_limit) {
            return Err(Stage::InputRefused);
        }
        if !self.started()
            && self.counts.inputs >= START_GIVE_UP_INPUTS
            && self.first_input.is_some_and(|since| now.saturating_duration_since(since) >= START_GIVE_UP)
        {
            return Err(Stage::OutputWait);
        }
        if self.inputs_since_output >= START_INPUTS
            && self.progress.is_some_and(|since| now.saturating_duration_since(since) >= output_limit)
        {
            return Err(Stage::OutputWait);
        }
        if self.quiet_asked.is_some_and(|at| now.saturating_duration_since(at) >= QUIET_KEYFRAME_WAIT) {
            return Err(Stage::OutputWait);
        }
        if self.inputs_since_real >= START_INPUTS
            && self
                .last_real_output
                .is_some_and(|since| now.saturating_duration_since(since) >= RUNNING_EMPTY)
        {
            return Err(Stage::OutputWait);
        }
        if self.keyframe_wait.is_some_and(|since| now.saturating_duration_since(since) >= KEYFRAME_WAIT) {
            return Err(Stage::KeyframeWait);
        }
        Ok(())
    }
}

/// How long one frame may wait for the encoder to ask for it and then for
/// its output, given the frame interval in 100 ns units: long enough that an
/// encoder answering each frame at once (NVIDIA's do) sends it on the same
/// tick, short enough to leave the tick its time for capture.
pub fn output_wait(frame_hns: i64) -> Duration {
    let interval = Duration::from_nanos(u64::try_from(frame_hns).unwrap_or(0).saturating_mul(100));
    (interval * 3 / 4).clamp(Duration::from_millis(4), Duration::from_millis(25))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    /// A scripted encoder: events in, calls out, checked against the rules.
    struct Script {
        pump: Pump,
        t0: Instant,
        now: Duration,
        /// Calls the encoder allows, as it counts them.
        allowed_inputs: u32,
        allowed_outputs: u32,
        violations: u32,
        /// Its outputs are keyframes.
        keyframes: bool,
    }

    impl Script {
        fn new() -> Self {
            Self {
                pump: Pump::default(),
                t0: Instant::now(),
                now: Duration::ZERO,
                allowed_inputs: 0,
                allowed_outputs: 0,
                violations: 0,
                keyframes: true,
            }
        }

        fn at(&self) -> Instant {
            self.t0 + self.now
        }

        fn advance(&mut self, by: Duration) {
            self.now += by;
        }

        fn need_input(&mut self) {
            self.allowed_inputs += 1;
            self.pump.on_event(Event::NeedInput);
        }

        fn have_output(&mut self) {
            self.allowed_outputs += 1;
            self.pump.on_event(Event::HaveOutput);
        }

        /// One captured frame: feed it if allowed.
        fn frame(&mut self) -> bool {
            let now = self.at();
            if !self.pump.take_input(now) {
                return false;
            }
            if self.allowed_inputs == 0 {
                self.violations += 1;
            } else {
                self.allowed_inputs -= 1;
            }
            self.pump.fed(now);
            true
        }

        /// Serves every output event; `change_first` answers the first with
        /// a stream change. Returns the frames that came out.
        fn serve(&mut self, change_first: &mut bool) -> u32 {
            let mut produced = 0;
            while self.pump.take_output() {
                if self.allowed_outputs == 0 {
                    self.violations += 1;
                    continue;
                }
                self.allowed_outputs -= 1;
                if std::mem::take(change_first) {
                    self.pump.stream_change();
                    continue;
                }
                self.pump.output(self.at());
                if self.keyframes {
                    self.pump.keyframe_sent();
                }
                produced += 1;
            }
            produced
        }
    }

    #[test]
    fn a_buffering_encoder_gets_its_frames_and_answers_without_a_timeout() {
        let mut s = Script::new();
        let mut change = false;
        s.need_input();
        let mut produced = 0;
        for frame in 0..10 {
            assert!(s.frame(), "frame {frame} goes in: the encoder asked for it");
            // Wants three frames before its first output.
            if frame >= 2 {
                s.have_output();
            }
            s.need_input();
            produced += s.serve(&mut change);
            assert_eq!(s.pump.check(s.at()), Ok(()));
            s.advance(33 * MS);
        }
        assert_eq!(produced, 8);
        assert_eq!(s.violations, 0);
        assert_eq!(s.pump.counts().skipped, 0);
        assert_eq!(s.pump.time_to_first_output(), Some(66 * MS));
    }

    #[test]
    fn a_stream_change_uses_up_its_event() {
        let mut s = Script::new();
        let mut change = true;
        s.need_input();
        assert!(s.frame());
        s.have_output();
        assert_eq!(s.serve(&mut change), 0, "the first output event brings the stream change only");
        assert!(!s.pump.take_output(), "no second call without a new event");
        s.have_output();
        assert_eq!(s.serve(&mut change), 1, "the frame comes with the next event");
        assert_eq!(s.violations, 0);
        assert_eq!(s.pump.counts().stream_changes, 1);
    }

    #[test]
    fn frames_wait_for_the_encoder_to_ask() {
        let mut s = Script::new();
        assert!(!s.frame(), "nothing goes in before the first request");
        s.need_input();
        assert!(s.pump.wants_input());
        assert!(s.frame());
        assert!(!s.pump.wants_input());
        assert!(!s.frame(), "one frame per request");
        s.pump.input_refused(s.at());
        assert!(!s.frame(), "a refused request is used up");
        assert_eq!(s.violations, 0);
        assert_eq!(s.pump.counts().skipped, 4);
    }

    #[test]
    fn the_start_watchdog_needs_both_frames_and_time() {
        let mut s = Script::new();
        let step = START_TIME / 7 + MS;
        // An encoder that asks for frames and never answers.
        for frame in 0..7 {
            s.need_input();
            assert!(s.frame());
            s.advance(step);
            assert_eq!(s.pump.check(s.at()), Ok(()), "frame {frame}: fewer than 8 frames isn't enough");
        }
        s.need_input();
        assert!(s.frame());
        assert_eq!(
            s.pump.check(s.at()),
            Err(Stage::OutputWait),
            "8 frames over the start time with nothing back"
        );

        let mut fast = Script::new();
        for _ in 0..20 {
            fast.need_input();
            assert!(fast.frame());
            fast.advance(10 * MS);
        }
        assert_eq!(fast.pump.check(fast.at()), Ok(()), "200 ms isn't enough, however many frames");
        fast.advance(START_TIME);
        assert_eq!(fast.pump.check(fast.at()), Err(Stage::OutputWait));
    }

    #[test]
    fn empty_outputs_are_progress_but_not_a_start() {
        let mut s = Script::new();
        let mut change = false;
        let mut given_up = None;
        for frame in 0..400 {
            s.need_input();
            assert!(s.frame());
            s.have_output();
            while s.pump.take_output() {
                s.allowed_outputs -= 1;
                s.pump.empty_output(s.at());
            }
            assert_eq!(s.serve(&mut change), 0);
            s.advance(33 * MS);
            if let Err(stage) = s.pump.check(s.at()) {
                given_up = Some((frame, stage));
                break;
            }
        }
        assert!(!s.pump.started(), "an empty output isn't a frame");
        let (frame, stage) = given_up.expect("empty outputs only, for ever, isn't working");
        assert_eq!(stage, Stage::OutputWait);
        assert!(frame as u128 * 33 >= START_GIVE_UP.as_millis() - 33, "given up after {frame} frames");
        assert_eq!(s.pump.counts().empty_outputs, frame + 1);
    }

    #[test]
    fn an_encoder_giving_only_empty_outputs_once_running_is_rebuilt() {
        let mut s = Script::new();
        let mut change = false;
        s.need_input();
        assert!(s.frame());
        s.have_output();
        assert_eq!(s.serve(&mut change), 1);
        s.pump.keyframe_sent();
        let mut asked = 0;
        let mut given_up = None;
        for frame in 0..600u32 {
            s.need_input();
            assert!(s.frame());
            s.have_output();
            while s.pump.take_output() {
                s.allowed_outputs -= 1;
                s.pump.empty_output(s.at());
            }
            s.advance(33 * MS);
            // The keyframe is asked for, and doesn't come either.
            if s.pump.quiet_keyframe_due(s.at()) {
                s.pump.quiet_keyframe_asked(s.at());
                asked += 1;
            }
            if let Err(stage) = s.pump.check(s.at()) {
                given_up = Some((frame, stage));
                break;
            }
        }
        let (frame, stage) = given_up.expect("only empty outputs, once running, isn't working");
        assert_eq!(stage, Stage::OutputWait);
        assert_eq!(asked, 1);
        let after = Duration::from_millis(33 * (u64::from(frame) + 1));
        let limit = RUNNING_QUIET + QUIET_KEYFRAME_WAIT;
        assert!(after >= limit && after < limit + 100 * MS, "{after:?}");

        // Not asked for at all: given up on all the same.
        let mut s = Script::new();
        s.need_input();
        assert!(s.frame());
        s.have_output();
        assert_eq!(s.serve(&mut change), 1);
        let mut given_up = None;
        for frame in 0..600u32 {
            s.need_input();
            assert!(s.frame());
            s.have_output();
            while s.pump.take_output() {
                s.allowed_outputs -= 1;
                s.pump.empty_output(s.at());
            }
            s.advance(33 * MS);
            if let Err(stage) = s.pump.check(s.at()) {
                given_up = Some((frame, stage));
                break;
            }
        }
        let (frame, stage) = given_up.expect("only empty outputs and no request isn't working");
        assert_eq!(stage, Stage::OutputWait);
        let after = Duration::from_millis(33 * (u64::from(frame) + 1));
        assert!(after >= RUNNING_EMPTY && after < RUNNING_EMPTY + 100 * MS, "{after:?}");
    }

    #[test]
    fn a_still_screen_gets_a_keyframe_asked_for_instead_of_a_rebuild() {
        // It skips every frame of a still screen, and sends a keyframe when
        // asked for one.
        let mut s = Script::new();
        let mut change = false;
        s.need_input();
        assert!(s.frame());
        s.have_output();
        assert_eq!(s.serve(&mut change), 1);
        let mut pending = false;
        let mut asked = 0;
        for frame in 0..1800u32 {
            s.need_input();
            assert!(s.frame());
            s.have_output();
            if std::mem::take(&mut pending) {
                assert_eq!(s.serve(&mut change), 1);
            } else {
                while s.pump.take_output() {
                    s.allowed_outputs -= 1;
                    s.pump.empty_output(s.at());
                }
            }
            s.advance(33 * MS);
            if s.pump.quiet_keyframe_due(s.at()) {
                s.pump.quiet_keyframe_asked(s.at());
                pending = true;
                asked += 1;
            }
            assert_eq!(s.pump.check(s.at()), Ok(()), "frame {frame}");
        }
        // About one every RUNNING_QUIET over the minute.
        assert!((10..=12).contains(&asked), "asked {asked} times");
        assert_eq!(s.violations, 0);
    }

    #[test]
    fn a_keyframe_every_two_seconds_with_empty_outputs_between_is_working() {
        let mut s = Script::new();
        s.pump.keyframe_sent();
        for frame in 0..900u32 {
            s.need_input();
            assert!(s.frame());
            s.have_output();
            while s.pump.take_output() {
                s.allowed_outputs -= 1;
                if frame % 60 == 0 {
                    s.pump.output(s.at());
                } else {
                    s.pump.empty_output(s.at());
                }
            }
            s.advance(33 * MS);
            assert_eq!(s.pump.check(s.at()), Ok(()), "frame {frame}");
        }
    }

    #[test]
    fn the_first_keyframe_is_asked_for_again_and_then_given_up_on() {
        let mut s = Script::new();
        s.keyframes = false;
        let mut change = false;
        let mut asked = 0;
        let mut given_up = None;
        for frame in 0..200u32 {
            s.need_input();
            assert!(s.frame());
            s.have_output();
            // Frames come out, but none is a keyframe.
            assert_eq!(s.serve(&mut change), 1);
            if s.pump.keyframe_due(s.at()) {
                s.pump.keyframe_asked(s.at());
                asked += 1;
            }
            s.advance(33 * MS);
            if let Err(stage) = s.pump.check(s.at()) {
                given_up = Some((frame, stage));
                break;
            }
        }
        let (frame, stage) = given_up.expect("no keyframe ever");
        assert_eq!(stage, Stage::KeyframeWait);
        let after = Duration::from_millis(33 * u64::from(frame));
        assert!(after >= KEYFRAME_WAIT - 33 * MS && after < KEYFRAME_WAIT + 100 * MS, "{after:?}");
        assert_eq!(asked, 6, "every 500 ms over 3 s");
        assert!(s.pump.started(), "it started: not a failure to remember");
    }

    #[test]
    fn a_change_of_the_stream_waits_for_a_keyframe_again() {
        let mut s = Script::new();
        s.keyframes = false;
        let mut change = false;
        s.need_input();
        assert!(s.frame());
        s.have_output();
        assert_eq!(s.serve(&mut change), 1);
        assert!(s.pump.keyframe_due(s.at()));
        s.pump.keyframe_sent();
        assert!(s.pump.keyframe_out() && !s.pump.keyframe_due(s.at()));
        s.advance(10 * KEYFRAME_WAIT);
        assert_eq!(s.pump.check(s.at()), Ok(()), "a running stream doesn't wait");
        s.pump.stream_restarted();
        assert!(!s.pump.keyframe_out());
        s.need_input();
        assert!(s.frame());
        s.have_output();
        assert_eq!(s.serve(&mut change), 1);
        s.advance(KEYFRAME_WAIT);
        assert_eq!(s.pump.check(s.at()), Err(Stage::KeyframeWait));
    }

    #[test]
    fn an_encoder_refusing_every_frame_it_asks_for_is_given_up_on() {
        // Before it starts: as long as it has to start.
        let mut s = Script::new();
        let mut given_up = None;
        for frame in 0..200u32 {
            s.need_input();
            assert!(s.pump.take_input(s.at()), "it asked");
            s.allowed_inputs -= 1;
            s.pump.input_refused(s.at());
            s.advance(33 * MS);
            if let Err(stage) = s.pump.check(s.at()) {
                given_up = Some((frame, stage));
                break;
            }
        }
        let (frame, stage) = given_up.expect("asking and refusing every frame isn't working");
        assert_eq!(stage, Stage::InputRefused);
        let after = Duration::from_millis(33 * (u64::from(frame) + 1));
        assert!(after >= START_TIME && after < START_TIME + 50 * MS, "{after:?}");

        // Once running: after the running stall.
        let mut s = Script::new();
        let mut change = false;
        s.need_input();
        assert!(s.frame());
        s.have_output();
        assert_eq!(s.serve(&mut change), 1);
        let mut given_up = None;
        for frame in 0..200u32 {
            s.need_input();
            assert!(s.pump.take_input(s.at()));
            s.allowed_inputs -= 1;
            s.pump.input_refused(s.at());
            s.advance(33 * MS);
            if let Err(stage) = s.pump.check(s.at()) {
                given_up = Some((frame, stage));
                break;
            }
        }
        let (frame, stage) = given_up.expect("refusing every frame once running isn't working either");
        assert_eq!(stage, Stage::InputRefused);
        let after = Duration::from_millis(33 * (u64::from(frame) + 1));
        assert!(after >= RUNNING_STALL && after < RUNNING_STALL + 50 * MS, "{after:?}");

        // One frame taken clears it.
        s.pump.fed(s.at());
        assert_eq!(s.pump.check(s.at()), Ok(()));
    }

    #[test]
    fn a_refused_frame_uses_up_one_request() {
        let mut s = Script::new();
        for _ in 0..3 {
            s.need_input();
        }
        assert!(s.frame());
        s.pump.input_refused(s.at());
        assert!(s.frame(), "the other two requests stand");
        assert!(s.frame());
        assert!(!s.frame());
        assert_eq!(s.pump.counts().skipped, 2);
    }

    #[test]
    fn an_encoder_holding_every_frame_is_given_up_on() {
        let mut s = Script::new();
        let mut change = false;
        s.need_input();
        assert!(s.frame());
        s.have_output();
        assert_eq!(s.serve(&mut change), 1);
        s.need_input();
        for _ in 0..10 {
            s.pump.no_frame(s.at());
            s.advance(190 * MS);
        }
        assert_eq!(s.pump.check(s.at()), Ok(()));
        s.advance(100 * MS);
        assert_eq!(s.pump.check(s.at()), Err(Stage::FramesHeld));
        assert!(s.frame(), "a frame going in clears it");
        assert_eq!(s.pump.check(s.at()), Ok(()));
    }

    #[test]
    fn an_encoder_that_never_asks_is_given_up_on() {
        let mut s = Script::new();
        assert!(!s.frame());
        s.advance(1400 * MS);
        assert!(!s.frame());
        assert_eq!(s.pump.check(s.at()), Ok(()));
        s.advance(100 * MS);
        assert_eq!(s.pump.check(s.at()), Err(Stage::NeedInputWait));
    }

    #[test]
    fn a_working_encoder_gets_longer_before_it_counts_as_stuck() {
        let mut s = Script::new();
        let mut change = false;
        s.need_input();
        assert!(s.frame());
        s.have_output();
        assert_eq!(s.serve(&mut change), 1);
        assert!(s.pump.started());
        // It stops asking for frames for a moment (the GPU is busy).
        assert!(!s.frame());
        s.advance(1900 * MS);
        assert_eq!(s.pump.check(s.at()), Ok(()));
        s.need_input();
        assert!(s.frame(), "asking again clears the wait");
        s.advance(1900 * MS);
        assert_eq!(s.pump.check(s.at()), Ok(()), "one frame waiting for its output is fine");
        // Frames keep going in and nothing comes back.
        for _ in 0..8 {
            s.need_input();
            assert!(s.frame());
        }
        s.advance(100 * MS);
        assert_eq!(s.pump.check(s.at()), Err(Stage::OutputWait));
    }

    #[test]
    fn the_output_wait_fits_in_a_frame() {
        assert_eq!(output_wait(333_333), Duration::from_nanos(24_999_975));
        assert_eq!(output_wait(166_666), Duration::from_nanos(12_499_950));
        assert_eq!(output_wait(1_000_000), 25 * MS);
        assert_eq!(output_wait(0), 4 * MS);
        assert_eq!(output_wait(-5), 4 * MS);
    }
}
