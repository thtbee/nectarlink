// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Videos in the Photos viewer (docs/protocol/photos.md §2.8, #1716): one at a
//! time, read from the phone in parts while it plays. Nothing is written to
//! the disk, and closing it ends the reads and frees the memory.
//!
//! [`reader`] is the file on the phone, the system opens and decodes it
//! (`video_source.rs` of each). On a Mac AVFoundation plays it too; elsewhere
//! [`engine`] plays what comes out.

use std::{
    sync::{Mutex, MutexGuard},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, Error};

use crate::{core_host, state::Changes};

#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) mod engine;
pub(crate) mod reader;
pub(crate) mod slow;

/// Why a video can't be played, or not on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Only Windows says which decoder is missing and that the card went, and only a Mac has them all.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) enum Failure {
    /// The phone isn't connected any more.
    Offline,
    /// The phone is connected over Bluetooth only, which doesn't carry videos.
    NoNetwork,
    /// The phone is away from this PC, and gives its photos only near it.
    Away,
    /// Photos or files are off for this PC on the phone.
    Denied,
    /// The phone still has too many reads open for this PC, also after a few more tries.
    Busy,
    /// The video is gone from the phone.
    Missing,
    /// It changed on the phone while it played.
    Changed,
    /// It's there, but the phone can't open it: from the cloud without the internet, say.
    Unread,
    /// The graphics card that decoded it was reset or went away. Opened again, it plays on that
    /// card, another one, or the processor.
    CardLost,
    /// This PC has no decoder for its format.
    NoDecoder,
    /// Windows has none for HEVC: an extension from its Store.
    NoHevc,
    /// Another kind of file, or a broken one.
    CantPlay,
    /// It was closed here.
    Closed,
}

impl Failure {
    /// The word QML picks its sentence by.
    fn word(self) -> &'static str {
        match self {
            Failure::Offline => "offline",
            Failure::NoNetwork => "network",
            Failure::Away => "away",
            Failure::Denied => "denied",
            Failure::Busy => "busy",
            Failure::Missing => "missing",
            Failure::Changed => "changed",
            Failure::Unread => "unread",
            Failure::CardLost => "card",
            Failure::NoDecoder => "decoder",
            Failure::NoHevc => "hevc",
            Failure::CantPlay | Failure::Closed => "format",
        }
    }
}

impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        match e {
            Error::PhoneAway => Failure::Away,
            Error::Denied | Error::NotPaired | Error::Unsupported => Failure::Denied,
            Error::Busy => Failure::Busy,
            Error::NotFound => Failure::Missing,
            Error::Protocol(_) => Failure::Unread,
            _ => Failure::Offline,
        }
    }
}

impl Failure {
    /// Why a part didn't come from a phone, which may be on Bluetooth by now: a read is refused
    /// there as by a phone that doesn't offer it, and one that was on its way when the network
    /// went is cut short.
    fn of(error: Error, on_bluetooth: impl FnOnce() -> bool) -> Self {
        let unsupported = matches!(error, Error::Unsupported);
        let failure = Failure::from(error);
        if (unsupported || failure == Failure::Offline) && on_bluetooth() {
            Failure::NoNetwork
        } else {
            failure
        }
    }
}

/// What a player does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    /// The file is being opened.
    Opening,
    /// It would play, but not enough of the video is here.
    Waiting,
    Playing,
    Paused,
    Ended,
    Failed(Failure),
}

/// What a video is, known once it's open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Facts {
    pub duration_us: i64,
    /// Quarter turns clockwise to show its pictures upright.
    pub turns: u8,
    /// The size of its pictures before they're turned; `None` without any.
    pub size: Option<(u32, u32)>,
    /// Samples a second and channels, with sound.
    pub sound: Option<(u32, u16)>,
}

/// How a player is steered, whatever plays it.
pub(crate) trait Control: Send {
    fn set_playing(&self, playing: bool);
    fn seek(&self, to_us: i64);
    /// 0 is silent, 1 as loud as the file.
    fn set_volume(&self, volume: f32);
    /// Tells its threads to end, and hands them over.
    fn close(self: Box<Self>) -> Vec<JoinHandle<()>>;
}

/// How a player is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Report {
    pub phase: Phase,
    pub position_us: i64,
    pub facts: Option<Facts>,
    /// The link brings the video slower than it plays.
    pub slow: bool,
}

/// What QML shows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct View {
    /// The item in the Photos gallery that's open, or "".
    pub item: String,
    /// What a `VideoView` shows it by.
    pub stream: String,
    /// "opening", "waiting", "playing", "paused", "ended", "failed", or "".
    pub phase: &'static str,
    /// Why it failed: "offline", "network", "away", "denied", "busy", "missing",
    /// "changed", "unread", "card", "decoder", "hevc" or "format".
    pub problem: &'static str,
    pub slow: bool,
    pub position_ms: f64,
    pub duration_ms: f64,
    pub turns: i32,
    pub has_sound: bool,
    pub volume: f32,
    pub muted: bool,
}

/// Whether this system has a player. On Linux an app built without FFmpeg's
/// headers has none.
const HAS_PLAYER: bool = cfg!(any(windows, target_os = "macos", linux_ffmpeg_video));

struct Open {
    /// Which one it is, so a report from one that was closed is told apart.
    number: u64,
    device: DeviceId,
    item: String,
    report: Report,
    /// The user wants it to play.
    playing: bool,
    /// Paused by the PC's rule for calls, not by the user.
    paused_for_call: bool,
    file: reader::VideoFile,
    control: Box<dyn Control>,
}

struct State {
    open: Option<Open>,
    /// How many were opened.
    count: u64,
    /// Kept from one video to the next while the app runs.
    volume: f32,
    muted: bool,
    /// Threads of closed players that may still be ending.
    ending: Vec<JoinHandle<()>>,
}

static STATE: Mutex<State> =
    Mutex::new(State { open: None, count: 0, volume: 1.0, muted: false, ending: Vec::new() });

/// How long quitting waits for a player in the middle of a picture.
const END_WAIT: Duration = Duration::from_secs(2);

fn lock() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn changed() {
    if let Some(host) = core_host::try_host() {
        host.hub.changed(Changes::VIDEO);
    }
}

/// The name its pictures go by. Each video has its own: the last picture of
/// one that's ending never shows in the next.
fn stream(number: u64) -> String {
    format!("photos-video-{number}")
}

/// Whether the video `item` of the phone in Photos can play here: this system
/// has a player, and the phone sends parts of a file (0.1.8 on).
pub(crate) fn can_play(item: &str) -> bool {
    HAS_PLAYER
        && crate::photos::gallery_has_video(item)
        && crate::photos::gallery_device().is_some_and(|device| {
            core_host::node().is_some_and(|node| node.peer_offers(device, nectarlink_core::PHOTOS_STREAM))
        })
}

/// Plays the video `item` of the phone in Photos from its start.
pub(crate) fn open(item: &str) {
    if !can_play(item) {
        return;
    }
    if let Some(device) = crate::photos::gallery_device() {
        open_at(device, item.to_owned(), 0);
    }
}

fn open_at(device: DeviceId, item: String, from_us: i64) {
    close();
    let mut state = lock();
    state.count += 1;
    let number = state.count;
    let file = reader::VideoFile::new(Box::new(reader::FromPhone { device, id: item.clone() }));
    let volume = state.loudness();
    let report = Report { phase: Phase::Opening, position_us: from_us, facts: None, slow: false };
    let started = crate::platform::video_source::play(
        file.clone(),
        stream(number),
        from_us,
        volume,
        Box::new(move |report| reported(number, report)),
    );
    match started {
        Ok(control) => {
            state.open = Some(Open {
                number,
                device,
                item,
                report,
                playing: true,
                paused_for_call: false,
                file,
                control,
            });
        }
        Err(e) => tracing::error!(error = %e, "can't start a video player"),
    }
    drop(state);
    changed();
}

/// A player's news, on its own thread.
fn reported(number: u64, report: Report) {
    {
        let mut state = lock();
        let Some(open) = state.open.as_mut().filter(|open| open.number == number) else { return };
        if open.report.phase != report.phase
            && let Phase::Failed(failure) = report.phase
        {
            tracing::info!(?failure, "a phone's video stopped playing");
        }
        if report.phase == Phase::Ended {
            open.playing = false;
        }
        open.report = report;
    }
    changed();
}

impl State {
    /// The volume as the player gets it.
    fn loudness(&self) -> f32 {
        if self.muted { 0.0 } else { self.volume }
    }

    fn set_playing(&mut self, playing: bool) {
        let Some(open) = &mut self.open else { return };
        open.playing = playing;
        open.paused_for_call = false;
        {
            if playing && open.report.phase == Phase::Ended {
                open.control.seek(0);
            }
            open.control.set_playing(playing);
        }
    }
}

/// Plays it on, or pauses it. One that failed is tried again where it was,
/// one that ended starts over.
pub(crate) fn toggle() {
    let mut state = lock();
    let Some(open) = &state.open else { return };
    if matches!(open.report.phase, Phase::Failed(_)) {
        let (device, item, at) = (open.device, open.item.clone(), open.report.position_us);
        drop(state);
        open_at(device, item, at);
        return;
    }
    let playing = !open.playing;
    state.set_playing(playing);
    drop(state);
    changed();
}

/// Pauses it for good: one a call paused doesn't play on after the call either.
pub(crate) fn pause() {
    let mut state = lock();
    if let Some(open) = &mut state.open {
        open.paused_for_call = false;
    }
    if state.open.as_ref().is_some_and(|open| open.playing) {
        state.set_playing(false);
        drop(state);
        changed();
    }
}

/// A trigger-action rule pauses PC media: what a call paused before plays on after it.
pub(crate) fn pause_for_rule() {
    let mut state = lock();
    if state.open.as_ref().is_some_and(|open| open.playing) {
        state.set_playing(false);
        drop(state);
        changed();
    }
}

/// The PC's rule for calls pauses media.
pub(crate) fn pause_for_call() {
    let mut state = lock();
    if state.open.as_ref().is_some_and(|open| open.playing) {
        state.set_playing(false);
        if let Some(open) = &mut state.open {
            open.paused_for_call = true;
        }
        drop(state);
        changed();
    }
}

/// The call is over: what it paused plays on.
pub(crate) fn resume_after_call() {
    let mut state = lock();
    if state.open.as_ref().is_some_and(|open| open.paused_for_call) {
        state.set_playing(true);
        drop(state);
        changed();
    }
}

/// Goes to this place in the video.
pub(crate) fn seek(to_ms: f64) {
    let mut state = lock();
    let Some(open) = &mut state.open else { return };
    if !to_ms.is_finite() || matches!(open.report.phase, Phase::Failed(_)) {
        return;
    }
    let to = (to_ms * 1000.0).max(0.0) as i64;
    open.control.seek(to);
    // At once, so the time bar stays where it was let go.
    open.report.position_us = to;
    drop(state);
    changed();
}

/// How loud, 0 to 1. Turning it up ends mute.
pub(crate) fn set_volume(volume: f32) {
    if volume.is_finite() {
        change_sound(|state| {
            state.volume = volume.clamp(0.0, 1.0);
            state.muted &= state.volume == 0.0;
        });
    }
}

pub(crate) fn set_muted(muted: bool) {
    change_sound(|state| state.muted = muted);
}

fn change_sound(change: impl FnOnce(&mut State)) {
    let mut state = lock();
    change(&mut state);
    if let Some(open) = &state.open {
        open.control.set_volume(state.loudness());
    }
    drop(state);
    changed();
}

/// Closes the video: its reads end at once, here and on the phone.
pub(crate) fn close() {
    let open = lock().open.take();
    let Some(open) = open else { return };
    {
        // First, so a decoder waiting for a part doesn't.
        open.file.close();
        let threads = open.control.close();
        let mut state = lock();
        state.ending.retain(|thread| !thread.is_finished());
        state.ending.extend(threads);
    }
    drop(open.item);
    changed();
}

/// The app quits: ends the player and waits for its threads, which use the
/// graphics card, before Qt goes.
pub(crate) fn shut_down() {
    close();
    let threads = std::mem::take(&mut lock().ending);
    let left = crate::mirror::join_by(threads, Instant::now() + END_WAIT);
    if left > 0 {
        tracing::warn!(left, "a video player is still busy at quit");
    }
}

pub(crate) fn view() -> View {
    let state = lock();
    let mut view = View {
        item: String::new(),
        stream: String::new(),
        phase: "",
        problem: "",
        slow: false,
        position_ms: 0.0,
        duration_ms: 0.0,
        turns: 0,
        has_sound: false,
        volume: state.volume,
        muted: state.muted,
    };
    let Some(open) = &state.open else { return view };
    view.item.clone_from(&open.item);
    view.stream = stream(open.number);
    view.slow = open.report.slow;
    view.position_ms = open.report.position_us as f64 / 1000.0;
    if let Some(facts) = open.report.facts {
        view.duration_ms = facts.duration_us as f64 / 1000.0;
        view.turns = facts.turns.into();
        view.has_sound = facts.sound.is_some();
    }
    view.phase = match open.report.phase {
        Phase::Opening => "opening",
        Phase::Failed(failure) => {
            view.problem = failure.word();
            "failed"
        }
        // What the user asked for shows at once, before the player says so.
        Phase::Ended if !open.playing => "ended",
        _ if !open.playing => "paused",
        Phase::Playing => "playing",
        _ => "waiting",
    };
    view
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn a_phones_answer_picks_what_to_say() {
        for (error, word) in [
            (Error::PhoneAway, "away"),
            (Error::Denied, "denied"),
            (Error::Busy, "busy"),
            (Error::NotFound, "missing"),
            (Error::Protocol("internal: can't read it".into()), "unread"),
            (Error::Offline, "offline"),
            (Error::Timeout, "offline"),
        ] {
            assert_eq!(Failure::of(error, || false).word(), word);
        }
        assert_eq!(Failure::of(Error::Unsupported, || false).word(), "denied");
    }

    #[test]
    fn on_bluetooth_a_video_needs_a_network_unless_the_phone_said_why_not() {
        for (error, word) in [
            (Error::Unsupported, "network"),
            (Error::Offline, "network"),
            (Error::Timeout, "network"),
            (Error::Denied, "denied"),
            (Error::PhoneAway, "away"),
            (Error::Busy, "busy"),
            (Error::NotFound, "missing"),
        ] {
            assert_eq!(Failure::of(error, || true).word(), word);
        }
    }

    #[test]
    fn a_call_pauses_what_plays_and_without_a_video_nothing_happens() {
        // Each of these finds nothing open.
        toggle();
        pause();
        pause_for_rule();
        pause_for_call();
        resume_after_call();
        seek(f64::NAN);
        close();
        let view = view();
        assert_eq!((view.item.as_str(), view.phase, view.stream.as_str()), ("", "", ""));
        assert!(!can_play("video:1") && !can_play("image:1"));

        // One test, as there's one player: a call pauses what plays, and only
        // that plays on after it.
        let asked = Arc::new(Mutex::new(Vec::new()));
        let phone = reader::tests::Phone::with(vec![0; 10]);
        let file = phone.file();
        lock().open = Some(Open {
            number: u64::MAX,
            device: DeviceId([7; 32]),
            item: "video:1".into(),
            report: Report { phase: Phase::Playing, position_us: 5_000_000, facts: None, slow: false },
            playing: true,
            paused_for_call: false,
            file: file.clone(),
            control: Box::new(Asked(asked.clone())),
        });
        let take = || std::mem::take(&mut *asked.lock().unwrap());
        pause_for_call();
        assert_eq!((super::view().phase, take()), ("paused", vec!["pause".to_owned()]));
        resume_after_call();
        assert_eq!((super::view().phase, take()), ("playing", vec!["play".to_owned()]));
        // Paused by the user, or played on by them during the call: left alone after it.
        toggle();
        pause_for_call();
        resume_after_call();
        assert_eq!((super::view().phase, take()), ("paused", vec!["pause".to_owned()]));
        toggle();
        pause_for_call();
        toggle();
        pause();
        resume_after_call();
        assert_eq!(super::view().phase, "paused");
        assert_eq!(take(), ["play", "pause", "play", "pause"]);
        // Its page left, or opened in the default player, during the call: it stays paused.
        toggle();
        pause_for_call();
        pause();
        resume_after_call();
        assert_eq!(super::view().phase, "paused");
        assert_eq!(take(), ["play", "pause"]);
        // A rule's pause during the call changes nothing about that, as with other players.
        toggle();
        pause_for_call();
        pause_for_rule();
        resume_after_call();
        assert_eq!(super::view().phase, "playing");
        pause_for_rule();
        resume_after_call();
        assert_eq!(super::view().phase, "paused");
        assert_eq!(take(), ["play", "pause", "play", "pause"]);
        // At the end, playing starts over.
        let ended = Report { phase: Phase::Ended, position_us: 0, facts: None, slow: false };
        reported(u64::MAX, ended);
        assert_eq!(super::view().phase, "ended");
        toggle();
        assert_eq!(take(), ["seek 0", "play"]);
        // News from one that was closed before changes nothing.
        reported(
            3,
            Report { phase: Phase::Failed(Failure::Offline), position_us: 0, facts: None, slow: false },
        );
        assert_eq!(super::view().problem, "");
        close();
        assert_eq!((take(), super::view().phase), (vec!["close".to_owned()], ""));
        assert_eq!(file.read(0, &mut [0]), Err(Failure::Closed));
    }

    /// Notes what a player is asked to do.
    struct Asked(Arc<Mutex<Vec<String>>>);

    impl Asked {
        fn note(&self, what: String) {
            self.0.lock().unwrap().push(what);
        }
    }

    impl Control for Asked {
        fn set_playing(&self, playing: bool) {
            self.note(if playing { "play" } else { "pause" }.into());
        }

        fn seek(&self, to_us: i64) {
            self.note(format!("seek {to_us}"));
        }

        // Another test turns the sound up and down meanwhile.
        fn set_volume(&self, _: f32) {}

        fn close(self: Box<Self>) -> Vec<JoinHandle<()>> {
            self.note("close".into());
            Vec::new()
        }
    }

    #[test]
    fn turning_it_up_ends_mute() {
        set_muted(true);
        assert!(lock().loudness() == 0.0);
        set_volume(0.5);
        assert!(lock().loudness() == 0.5 && !view().muted);
        set_muted(true);
        set_volume(0.0);
        assert!(view().muted, "down to nothing stays muted");
        set_volume(1.0);
        set_volume(f32::NAN);
        assert!(lock().loudness() == 1.0);
    }
}
