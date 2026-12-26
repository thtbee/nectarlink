// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The stylus of a phone or tablet viewing this PC's screen, played on a pen
//! tablet of this PC's own (`docs/protocol/mirror.md` §4.2): a uinput tablet
//! on Linux (`linux/pen.rs`), a synthetic pen on Windows (`win/pen.rs`).
//!
//! Each sample is shown at the pace the phone measured it, whatever bursts the
//! network delivered it in ([`PenPlayout`]), by a thread of its own that wakes
//! for each one. A pen the phone stopped telling about (the link dropped) is
//! lifted, so it's never left pressed. The tablet lasts while the phone views
//! the screen, and goes with it. A tablet bound to its thread keeps the
//! thread too, between strokes, rather than a new device and thread for each
//! time the pen comes near.

use std::{
    io,
    sync::{LazyLock, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use nectarlink_core::PenSample;
use nectarlink_protocol::pen::{LOST_AFTER, PenPlayout};

use crate::platform::pen::{PlatformAlarm, PlatformTablet};

/// A pen tablet that shows the phone's pen on this PC.
pub(crate) trait Tablet: Sized + Send {
    /// Whether the tablet is better made as soon as the phone says it has a
    /// stylus, before the first stroke: a new device takes the compositor a
    /// moment, and a stroke started before would be lost.
    const OPENS_AHEAD: bool;
    /// Whether the tablet is made, used and let go on one thread: it's let go
    /// when the playing thread ends, and made again on the next. The thread
    /// then stays while the phone views the screen, idle between strokes, and
    /// ends on [`release`] or after [`KEEP_BOUND_TABLET_FOR`] without a word
    /// from the phone.
    const BOUND_TO_THREAD: bool = false;

    /// Makes a tablet for the screen the phone shows, as that screen is now.
    fn open() -> io::Result<Self>;
    /// Whether the screen the phone shows is still the one the tablet was
    /// made for.
    fn fits_screen(&self) -> bool;
    /// Takes the pen to `sample`: in or out of range, touching or not, its
    /// buttons. Shown on [`flush`](Tablet::flush).
    fn follow(&mut self, sample: &PenSample);
    /// Lifts the pen, lets go of its buttons and takes it out of range, if
    /// it's in range. Shown on [`flush`](Tablet::flush).
    fn take_away(&mut self);
    fn is_near(&self) -> bool;
    fn is_touching(&self) -> bool;
    /// Shows what [`follow`](Tablet::follow) and
    /// [`take_away`](Tablet::take_away) changed.
    fn flush(&mut self);
    /// When the pen has to be shown again though nothing changed, for a
    /// system that drops a pen it isn't told about.
    fn refresh_at(&self) -> Option<Instant> {
        None
    }
    /// Shows the pen again as it is.
    fn refresh(&mut self) {}
}

/// Wakes the playing thread when samples come.
pub(crate) trait Alarm: Sync {
    fn ring(&self);
    /// Sleeps until `deadline`, or until rung. A ring while awake ends the
    /// next sleep at once, so none is lost.
    fn sleep_until(&self, deadline: Instant);
}

struct Pen<T> {
    tablet: Option<T>,
    /// The phone's samples, each waiting for the moment it's due.
    playout: PenPlayout,
    stroke: StrokeStats,
    /// When the phone last said anything about the pen.
    heard_at: Instant,
    /// Whether the thread that shows the samples runs.
    playing: bool,
    /// Whether the phone viewing now said anything of its pen: then it has
    /// a stylus, and a tablet made ahead ([`Tablet::OPENS_AHEAD`]) is wanted.
    heard_from_phone: bool,
    /// The phone stopped viewing: the playing thread lifts the pen and lets
    /// the tablet go, as the tablet is the thread's to use.
    release_asked: bool,
    /// The pen has to be lifted now (Windows' secure desktop): the playing
    /// thread does it, as the tablet is the thread's to use.
    lift_asked: bool,
    /// When making the tablet last failed: it isn't tried again for
    /// [`RETRY_AFTER`], not for every sample.
    failed_at: Option<Instant>,
}

impl<T: Tablet> Pen<T> {
    fn new(now: Instant) -> Self {
        Self {
            tablet: None,
            playout: PenPlayout::default(),
            stroke: StrokeStats::default(),
            heard_at: now,
            playing: false,
            heard_from_phone: false,
            release_asked: false,
            lift_asked: false,
            failed_at: None,
        }
    }

    fn is_near(&self) -> bool {
        self.tablet.as_ref().is_some_and(T::is_near)
    }

    /// Makes sure there's a tablet, made for the screen as it is now. A
    /// screen that changed gets a new one, but only while no pen is in range
    /// of the old.
    fn ensure_tablet(&mut self, now: Instant) {
        let usable = self.tablet.as_ref().is_some_and(|tablet| tablet.is_near() || tablet.fits_screen());
        if usable {
            return;
        }
        self.tablet = None;
        if self.failed_lately(now) {
            return;
        }
        match T::open() {
            Ok(tablet) => {
                self.tablet = Some(tablet);
                self.failed_at = None;
            }
            Err(error) => {
                if self.failed_at.is_none() {
                    tracing::warn!(%error, "couldn't make the pen tablet");
                } else {
                    tracing::debug!(%error, "still couldn't make the pen tablet");
                }
                self.failed_at = Some(now);
            }
        }
    }

    fn failed_lately(&self, now: Instant) -> bool {
        self.failed_at.is_some_and(|at| now.saturating_duration_since(at) < RETRY_AFTER)
    }

    /// Whether a tablet should be made now, ahead of the pen coming near.
    fn wants_tablet_ahead(&self, now: Instant) -> bool {
        T::OPENS_AHEAD && self.heard_from_phone && self.tablet.is_none() && !self.failed_lately(now)
    }

    /// Takes the phone's word on its pen, come at `arrived`: `samples`, oldest
    /// first, or none when it only said the pen is where it was. Returns
    /// whether the playing thread has to start.
    fn hear(&mut self, samples: &[PenSample], arrived: Instant) -> bool {
        self.heard_at = arrived;
        self.heard_from_phone = true;
        for sample in samples {
            self.playout.push(*sample, arrived);
        }
        let waiting = !self.playout.is_empty() || self.is_near() || self.wants_tablet_ahead(arrived);
        let start = waiting && !self.playing;
        self.playing |= start;
        start
    }

    /// The phone stopped viewing: forgets its samples and its clock, and has
    /// the pen lifted and the tablet let go, at once if no thread plays, else
    /// by the thread. Returns whether the thread has to be woken.
    fn release(&mut self) -> bool {
        self.playout = PenPlayout::default();
        self.heard_from_phone = false;
        if !self.playing {
            self.tablet = None;
            return false;
        }
        self.release_asked = true;
        true
    }

    /// Lifts the pen now and drops what waits, rather than once the phone is
    /// lost: by the thread if one plays, else there's no pen near to lift.
    /// Returns whether the thread has to be woken.
    #[cfg(any(windows, test))]
    fn lift_now(&mut self) -> bool {
        self.playout.clear();
        if !self.playing {
            return false;
        }
        self.lift_asked = true;
        true
    }

    /// The playing thread ends, `step` having found nothing more to do.
    fn stop_playing(&mut self) {
        self.playing = false;
        if T::BOUND_TO_THREAD {
            self.tablet = None;
        }
    }

    /// Shows every sample due by `now`, in order.
    fn play_due(&mut self, now: Instant) {
        while let Some(next) = self.playout.pop_due(now) {
            let sample = next.sample;
            if !self.is_near() && sample.is_near() {
                // What's already waiting goes out on the tablet it was meant for.
                if let Some(tablet) = self.tablet.as_mut() {
                    tablet.flush();
                }
                self.ensure_tablet(now);
            }
            let Some(tablet) = self.tablet.as_mut() else { continue };
            let was_touching = tablet.is_touching();
            tablet.follow(&sample);
            if tablet.is_touching() {
                self.stroke.record(&sample, now.saturating_duration_since(next.due));
            } else if was_touching {
                self.stroke.finish(self.playout.delay());
            }
        }
        if let Some(tablet) = self.tablet.as_mut() {
            tablet.flush();
        }
    }

    /// Lifts the pen and takes it out of range.
    fn lift(&mut self) {
        if let Some(tablet) = self.tablet.as_mut() {
            tablet.take_away();
            tablet.flush();
        }
        self.stroke.finish(self.playout.delay());
    }

    /// Lifts the pen and drops the samples waiting: the phone stopped telling
    /// about it.
    fn take_away(&mut self) {
        self.playout.clear();
        self.lift();
    }

    /// Does what's due by `now`: shows the samples due, lifts a pen the phone
    /// stopped telling about, shows the pen again where the system wants it.
    /// Returns when to come back, or `None` once the pen is away and nothing
    /// waits.
    fn step(&mut self, now: Instant) -> Option<Instant> {
        if std::mem::take(&mut self.release_asked) {
            // What waits now came after the release, from the next phone.
            self.lift();
            self.tablet = None;
        }
        if std::mem::take(&mut self.lift_asked) {
            self.take_away();
        }
        if self.wants_tablet_ahead(now) {
            self.ensure_tablet(now);
        }
        self.play_due(now);
        let lost_at = self.heard_at + LOST_AFTER;
        if self.is_near() && now >= lost_at {
            self.take_away();
        }
        if let Some(tablet) = self.tablet.as_mut()
            && tablet.refresh_at().is_some_and(|at| at <= now)
        {
            tablet.refresh();
        }
        let refresh_at = self.tablet.as_ref().and_then(T::refresh_at);
        let lost_at = self.is_near().then_some(lost_at);
        let due = [self.playout.next_due(), lost_at, refresh_at].into_iter().flatten().min();
        due.or_else(|| self.keep_bound_tablet_until(now))
    }

    /// Until when the thread stays idle for a tablet bound to it, for the
    /// pen's next stroke in this viewing session; `None` once the phone has
    /// been silent for [`KEEP_BOUND_TABLET_FOR`], and the thread ends.
    fn keep_bound_tablet_until(&self, now: Instant) -> Option<Instant> {
        if !T::BOUND_TO_THREAD || self.tablet.is_none() {
            return None;
        }
        let until = self.heard_at + KEEP_BOUND_TABLET_FOR;
        (now < until).then_some(until)
    }
}

/// How one stroke, from the tip touching to it lifting, kept the pen's pace:
/// said in the log, so a stroke that stuttered can be told from the network.
#[derive(Debug, Default)]
struct StrokeStats {
    samples: u32,
    first_time_us: u64,
    last_time_us: u64,
    /// Samples shown more than [`LATE_BY`] after they were due.
    late: u32,
    latest: Duration,
}

impl StrokeStats {
    fn record(&mut self, sample: &PenSample, behind: Duration) {
        if self.samples == 0 {
            self.first_time_us = sample.time_us;
        }
        self.samples += 1;
        self.last_time_us = sample.time_us;
        if behind > LATE_BY {
            self.late += 1;
        }
        self.latest = self.latest.max(behind);
    }

    fn finish(&mut self, delay: Duration) {
        let stroke = std::mem::take(self);
        if stroke.samples < 2 {
            return;
        }
        let span_us = stroke.last_time_us.saturating_sub(stroke.first_time_us).max(1);
        let rate_hz = f64::from(stroke.samples - 1) * 1_000_000.0 / span_us as f64;
        tracing::debug!(
            samples = stroke.samples,
            span_ms = span_us / 1_000,
            rate_hz = rate_hz.round(),
            delay_ms = delay.as_secs_f64() * 1_000.0,
            late = stroke.late,
            latest_ms = stroke.latest.as_secs_f64() * 1_000.0,
            "pen stroke played"
        );
    }
}

/// A sample shown later than this after it was due counts as late in a
/// stroke's log line: the thread wakes within tens of microseconds.
const LATE_BY: Duration = Duration::from_millis(1);

/// How long a tablet the system wouldn't make isn't asked for again.
const RETRY_AFTER: Duration = Duration::from_secs(10);

/// How long a tablet bound to its thread ([`Tablet::BOUND_TO_THREAD`]) and
/// the thread stay without a word from the phone, though it still views the
/// screen: a phone put down for this long gets a new one when it draws again.
const KEEP_BOUND_TABLET_FOR: Duration = Duration::from_secs(60);

static PEN: LazyLock<Mutex<Pen<PlatformTablet>>> = LazyLock::new(|| Mutex::new(Pen::new(Instant::now())));
static ALARM: LazyLock<PlatformAlarm> = LazyLock::new(PlatformAlarm::new);

fn pen() -> MutexGuard<'static, Pen<PlatformTablet>> {
    PEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether this PC can show the phone's pen (`mirror.pen`).
pub fn is_available() -> bool {
    crate::platform::pen::is_available()
}

/// Readies the pen for a phone that starts viewing the screen: notes the
/// screen's size, and lets a tablet that failed before be tried again. It
/// waits on the UI thread on Linux: not for the pen's lock.
pub fn prepare() {
    crate::platform::pen::note_screen();
    pen().failed_at = None;
}

/// Schedules `samples`, oldest first, each to be shown at the pace the phone
/// measured it ([`PenPlayout`]). None means the phone only said the pen is
/// still where it was. Returns at once.
///
/// Any word from the phone means it has a stylus: the platform's tablet is
/// made then, on the playing thread, if it's better made ahead
/// ([`Tablet::OPENS_AHEAD`]), as the phone says so once it shows the screen.
pub fn follow(samples: &[PenSample]) {
    let mut pen = pen();
    let start = pen.hear(samples, Instant::now());
    if start && std::thread::Builder::new().name("nectarlink-pen".into()).spawn(play).is_err() {
        pen.playing = false;
        tracing::warn!("couldn't start the pen tablet's thread");
    }
    drop(pen);
    ALARM.ring();
}

/// Lifts the pen and takes it out of range at once, dropping the samples
/// waiting: the system won't take the pen for now (Windows' secure desktop),
/// and it must not stay pressed until the phone counts as lost.
#[cfg(windows)]
pub fn take_away() {
    let wake = pen().lift_now();
    if wake {
        ALARM.ring();
    }
}

/// Lifts the pen, takes it out of range and lets the tablet go: the phone
/// stopped viewing.
pub fn release() {
    let wake = pen().release();
    if wake {
        ALARM.ring();
    }
}

/// Shows each sample when it's due, until the pen is away and nothing waits
/// (or, for a tablet bound to this thread, until the phone stops viewing).
fn play() {
    crate::platform::pen::prime_thread();
    loop {
        let wake_at = {
            let mut pen = pen();
            let wake_at = pen.step(Instant::now());
            if wake_at.is_none() {
                pen.stop_playing();
            }
            wake_at
        };
        let Some(wake_at) = wake_at else {
            // The screen as it is now, for the next stroke's tablet: read
            // here, as the pen goes, rather than holding up the next stroke.
            crate::platform::pen::note_screen();
            return;
        };
        ALARM.sleep_until(wake_at);
    }
}

#[cfg(test)]
mod tests {
    use nectarlink_core::{PenContact, PenTool};

    use super::*;

    thread_local! {
        /// What the last tablet let go of on this thread was shown.
        static SHOWN_BY_LAST_DROPPED: std::cell::RefCell<Vec<PenContact>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    /// A tablet that remembers what it was shown, made ahead if `AHEAD`, and
    /// bound to the playing thread if `BOUND`.
    #[derive(Debug, Default)]
    struct FakeTablet<const AHEAD: bool = false, const BOUND: bool = false> {
        near: bool,
        touching: bool,
        pending: Vec<PenContact>,
        shown: Vec<PenContact>,
        flushes: u32,
        refreshes: u32,
        refresh_at: Option<Instant>,
    }

    impl<const AHEAD: bool, const BOUND: bool> Tablet for FakeTablet<AHEAD, BOUND> {
        const OPENS_AHEAD: bool = AHEAD;
        const BOUND_TO_THREAD: bool = BOUND;

        fn open() -> io::Result<Self> {
            Ok(Self::default())
        }
        fn fits_screen(&self) -> bool {
            true
        }
        fn follow(&mut self, sample: &PenSample) {
            if sample.contact == PenContact::Away {
                self.take_away();
                return;
            }
            self.near = true;
            self.touching = sample.contact == PenContact::Touch;
            self.pending.push(sample.contact);
        }
        fn take_away(&mut self) {
            if self.near {
                self.pending.push(PenContact::Away);
            }
            self.near = false;
            self.touching = false;
        }
        fn is_near(&self) -> bool {
            self.near
        }
        fn is_touching(&self) -> bool {
            self.touching
        }
        fn flush(&mut self) {
            self.flushes += 1;
            self.shown.append(&mut self.pending);
        }
        fn refresh_at(&self) -> Option<Instant> {
            self.refresh_at.filter(|_| self.near)
        }
        fn refresh(&mut self) {
            self.refreshes += 1;
            self.refresh_at = None;
        }
    }

    impl<const AHEAD: bool, const BOUND: bool> Drop for FakeTablet<AHEAD, BOUND> {
        fn drop(&mut self) {
            SHOWN_BY_LAST_DROPPED.set(std::mem::take(&mut self.shown));
        }
    }

    /// A tablet the system won't make.
    #[derive(Debug)]
    struct BrokenTablet;

    impl Tablet for BrokenTablet {
        const OPENS_AHEAD: bool = false;

        fn open() -> io::Result<Self> {
            Err(io::Error::other("no tablet here"))
        }
        fn fits_screen(&self) -> bool {
            unreachable!()
        }
        fn follow(&mut self, _: &PenSample) {
            unreachable!()
        }
        fn take_away(&mut self) {
            unreachable!()
        }
        fn is_near(&self) -> bool {
            unreachable!()
        }
        fn is_touching(&self) -> bool {
            unreachable!()
        }
        fn flush(&mut self) {
            unreachable!()
        }
    }

    const SAMPLE_GAP_US: u64 = 2_000;

    fn sample(contact: PenContact, time_us: u64) -> PenSample {
        PenSample {
            x: 0.5,
            y: 0.5,
            contact,
            tool: PenTool::Pen,
            pressure: if contact == PenContact::Touch { 0.5 } else { 0.0 },
            tilt_x: 0.0,
            tilt_y: 0.0,
            buttons: 0,
            time_us,
        }
    }

    fn pushed<T: Tablet>(contacts: &[PenContact], arrived: Instant) -> Pen<T> {
        let mut pen = Pen::new(arrived);
        for (index, &contact) in contacts.iter().enumerate() {
            pen.playout.push(sample(contact, index as u64 * SAMPLE_GAP_US), arrived);
        }
        pen
    }

    fn shown<const AHEAD: bool, const BOUND: bool>(pen: &Pen<FakeTablet<AHEAD, BOUND>>) -> &[PenContact] {
        pen.tablet.as_ref().map_or(&[], |tablet| &tablet.shown)
    }

    #[test]
    fn samples_wait_for_their_moment_and_go_in_order() {
        let arrived = Instant::now();
        let contacts = [PenContact::Hover, PenContact::Touch, PenContact::Touch, PenContact::Hover];
        let mut pen = pushed::<FakeTablet>(&contacts, arrived);

        let come_back_at = pen.step(arrived);
        assert!(shown(&pen).is_empty(), "nothing is due the moment it arrives");
        let come_back_at = come_back_at.expect("samples wait");
        assert!(come_back_at > arrived);

        pen.step(come_back_at);
        assert_eq!(shown(&pen), &[PenContact::Hover], "only the first is due then");

        pen.step(arrived + LOST_AFTER / 2);
        assert_eq!(shown(&pen), &contacts);
    }

    #[test]
    fn a_pen_the_phone_stopped_telling_about_is_lifted() {
        let arrived = Instant::now();
        let mut pen = pushed::<FakeTablet>(&[PenContact::Touch], arrived);
        let while_heard = arrived + LOST_AFTER / 2;
        assert_eq!(pen.step(while_heard), Some(arrived + LOST_AFTER), "back to check on it");
        assert!(pen.is_near());

        assert_eq!(pen.step(arrived + LOST_AFTER), None, "away and nothing waits: the thread ends");
        assert_eq!(shown(&pen), &[PenContact::Touch, PenContact::Away]);
    }

    #[test]
    fn releasing_lifts_the_pen_drops_what_waits_and_lets_the_tablet_go() {
        let arrived = Instant::now();
        let mut pen = pushed::<FakeTablet>(&[PenContact::Touch, PenContact::Touch], arrived);
        let first_due = pen.playout.next_due().expect("waiting");
        pen.step(first_due);
        pen.release_asked = true;
        pen.playout.clear();

        assert_eq!(pen.step(first_due), None);
        assert!(pen.tablet.is_none());
        let shown_before_going = SHOWN_BY_LAST_DROPPED.take();
        assert_eq!(shown_before_going, [PenContact::Touch, PenContact::Away], "lifted before it went");
    }

    #[test]
    fn the_pen_is_shown_again_when_the_tablet_wants() {
        let arrived = Instant::now();
        let mut pen = pushed::<FakeTablet>(&[PenContact::Hover], arrived);
        let due = pen.playout.next_due().expect("waiting");
        pen.step(due);
        let refresh_at = due + Duration::from_millis(50);
        pen.tablet.as_mut().expect("made").refresh_at = Some(refresh_at);

        assert_eq!(pen.step(due), Some(refresh_at), "the refresh comes before the pen is lost");
        pen.step(refresh_at);
        assert_eq!(pen.tablet.as_ref().expect("made").refreshes, 1);
    }

    /// Plays everything waiting on `pen`, as the playing thread would.
    fn play_out<T: Tablet>(pen: &mut Pen<T>, from: Instant) {
        let mut now = from;
        while let Some(wake_at) = pen.step(now) {
            now = wake_at;
        }
    }

    #[test]
    fn a_tablet_made_ahead_is_made_once_the_phone_says_it_has_a_stylus() {
        let arrived = Instant::now();
        let mut pen = Pen::<FakeTablet<true>>::new(arrived);
        assert_eq!(pen.step(arrived), None);
        assert!(pen.tablet.is_none(), "not before the phone says anything");

        assert!(pen.hear(&[sample(PenContact::Away, 0)], arrived), "the thread makes it");
        play_out(&mut pen, arrived);
        assert!(pen.tablet.is_some());
        assert!(shown(&pen).is_empty(), "nothing to show yet");
    }

    #[test]
    fn a_release_lets_the_tablet_go_and_it_isnt_made_again_unasked() {
        let arrived = Instant::now();
        let mut pen = Pen::<FakeTablet<true>>::new(arrived);
        pen.hear(&[sample(PenContact::Away, 0)], arrived);
        play_out(&mut pen, arrived);
        pen.playing = false;

        assert!(!pen.release(), "no thread to wake");
        assert!(pen.tablet.is_none());
        assert_eq!(pen.step(arrived), None);
        assert!(pen.tablet.is_none());
    }

    #[test]
    fn samples_from_the_next_phone_survive_the_release_before_them() {
        let arrived = Instant::now();
        let mut pen = Pen::<FakeTablet<true>>::new(arrived);
        pen.hear(&[sample(PenContact::Touch, 0)], arrived);
        let first_due = pen.playout.next_due().expect("waiting");
        pen.step(first_due);
        assert!(pen.is_near());

        // The thread plays, so the release waits for it, and the next phone
        // is heard before the thread wakes.
        assert!(pen.release());
        let next_arrived = first_due + Duration::from_millis(5);
        let next_stroke = [sample(PenContact::Hover, 10_000_000), sample(PenContact::Touch, 10_002_000)];
        pen.hear(&next_stroke, next_arrived);

        play_out(&mut pen, next_arrived);
        assert_eq!(
            SHOWN_BY_LAST_DROPPED.take(),
            [PenContact::Touch, PenContact::Away],
            "the old tablet lifted, then went"
        );
        assert_eq!(
            shown(&pen),
            &[PenContact::Hover, PenContact::Touch, PenContact::Away],
            "on a new tablet, lifted once the phone fell silent"
        );
    }

    #[test]
    fn a_tablet_bound_to_the_thread_goes_with_it() {
        let arrived = Instant::now();
        let mut pen = Pen::<FakeTablet<false, true>>::new(arrived);
        assert!(pen.hear(&[sample(PenContact::Hover, 0), sample(PenContact::Away, 2_000)], arrived));
        play_out(&mut pen, arrived);
        assert!(pen.tablet.is_some(), "made by the thread while the pen was near");
        pen.stop_playing();
        assert!(pen.tablet.is_none());
        assert_eq!(SHOWN_BY_LAST_DROPPED.take(), [PenContact::Hover, PenContact::Away]);

        let mut unbound = Pen::<FakeTablet>::new(arrived);
        unbound.hear(&[sample(PenContact::Hover, 0)], arrived);
        play_out(&mut unbound, arrived);
        unbound.stop_playing();
        assert!(unbound.tablet.is_some(), "kept for the next stroke");
    }

    #[test]
    fn a_tablet_bound_to_the_thread_stays_for_the_next_stroke() {
        let arrived = Instant::now();
        let mut pen = Pen::<FakeTablet<false, true>>::new(arrived);
        assert!(pen.hear(&[sample(PenContact::Touch, 0), sample(PenContact::Away, 2_000)], arrived));
        let mut now = arrived;
        let idle_until = loop {
            let wake_at = pen.step(now).expect("the stroke plays, then the thread waits");
            if shown(&pen).last() == Some(&PenContact::Away) {
                break wake_at;
            }
            now = wake_at;
        };
        assert_eq!(idle_until, arrived + KEEP_BOUND_TABLET_FOR, "waits for the next stroke");
        assert!(pen.tablet.is_some(), "the same tablet, not one per stroke");

        let next = now + Duration::from_secs(5);
        assert!(!pen.hear(&[sample(PenContact::Hover, 5_002_000)], next), "no second thread");
        while shown(&pen).len() < 3 {
            now = pen.step(now.max(next)).expect("the next stroke plays");
        }
        assert_eq!(shown(&pen), &[PenContact::Touch, PenContact::Away, PenContact::Hover]);

        // Silent for long enough, the thread ends and lets the tablet go.
        let silent = next + KEEP_BOUND_TABLET_FOR;
        assert_eq!(pen.step(silent), None);
        pen.stop_playing();
        assert!(pen.tablet.is_none());
    }

    #[test]
    fn a_release_ends_an_idle_bound_thread() {
        let arrived = Instant::now();
        let mut pen = Pen::<FakeTablet<false, true>>::new(arrived);
        pen.hear(&[sample(PenContact::Hover, 0), sample(PenContact::Away, 2_000)], arrived);
        let mut now = arrived;
        loop {
            let wake_at = pen.step(now).expect("plays, then idles");
            if shown(&pen).last() == Some(&PenContact::Away) {
                break;
            }
            now = wake_at;
        }
        assert!(pen.tablet.is_some(), "idle, not ended");
        assert!(pen.release(), "the idle thread is woken");
        assert_eq!(pen.step(now), None, "and ends");
        assert!(pen.tablet.is_none());
    }

    #[test]
    fn a_pen_lifted_now_goes_away_before_it_would_be_lost() {
        let arrived = Instant::now();
        let mut pen = pushed::<FakeTablet>(&[PenContact::Touch, PenContact::Touch], arrived);
        pen.playing = true;
        let first_due = pen.playout.next_due().expect("waiting");
        pen.step(first_due);
        assert!(pen.tablet.as_ref().is_some_and(|tablet| tablet.is_touching()));

        assert!(pen.lift_now(), "the playing thread lifts it");
        assert!(pen.playout.is_empty(), "what waited is dropped");
        assert_eq!(pen.step(first_due), None, "lifted at once, not after LOST_AFTER");
        assert_eq!(shown(&pen), &[PenContact::Touch, PenContact::Away]);

        let mut idle = Pen::<FakeTablet>::new(arrived);
        assert!(!idle.lift_now(), "no thread, no pen near");
    }

    #[test]
    fn a_pen_coming_near_on_a_tablet_that_cant_be_made_is_dropped() {
        let arrived = Instant::now();
        let mut pen = pushed::<BrokenTablet>(&[PenContact::Hover, PenContact::Touch], arrived);
        let played_at = arrived + LOST_AFTER / 2;
        assert_eq!(pen.step(played_at), None);
        assert!(pen.tablet.is_none());
        let first_failure = pen.failed_at.expect("failed");

        pen.ensure_tablet(first_failure + RETRY_AFTER / 2);
        assert_eq!(pen.failed_at, Some(first_failure), "not asked again so soon");
        let later = first_failure + RETRY_AFTER;
        pen.ensure_tablet(later);
        assert_eq!(pen.failed_at, Some(later), "asked again in a while");
    }
}
