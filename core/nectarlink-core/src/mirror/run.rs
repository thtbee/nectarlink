// SPDX-License-Identifier: MPL-2.0
//! Which mirroring a stop, a notice or a stream is about (`run`, docs/protocol/mirror.md §2.2).
//!
//! `session` only says the place: 0 is the phone's screen, its sound, its screen as webcam, a
//! PC's screen, its webcam and Play on phone, one after the other or both ways at once. The side
//! that asks numbers each one, always higher than the last, and everything about it carries that
//! number. One rule goes for both sides: **a stop ends what has its number and what's older, and
//! leaves what's newer.** Without a number the older rules hold, by which it ends whatever is on.
//!
//! A number never allows anything. What this device's own user, a lock or a lost connection
//! ends doesn't come through here: that's everything, whatever its number.

use std::collections::HashMap;

use super::*;

/// What a device sees of this PC as session 0, as far as "Allow once" tells them apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Seen {
    Screen,
    Camera,
    /// Play on phone, which has an offer of its own.
    Player,
}

impl Seen {
    pub(super) fn of(options: &MirrorStart) -> Seen {
        if options.camera {
            Seen::Camera
        } else if options.watch.is_some() {
            Seen::Player
        } else {
            Seen::Screen
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Asked {
    run: u64,
    /// The one before it, which stays if the other side doesn't take this one.
    before: Option<u64>,
}

type Place = (DeviceId, u32);

/// The numbers of the mirrorings with each device, by session.
#[derive(Debug, Default)]
pub(crate) struct MirrorRuns {
    /// The newest this device asked for, until it's stopped on either side. It outlives a lost
    /// connection: a phone's picture may still come over the next one.
    asked: HashMap<Place, Asked>,
    /// The newest the other device asked for that this one took, or asks its user about.
    given: HashMap<Place, u64>,
    /// The highest number the other device stopped. Its start may come after the stop, as the
    /// two are handled side by side.
    over: HashMap<Place, u64>,
    /// On a PC: what each device sees of it now.
    seen: HashMap<DeviceId, Seen>,
    /// On a PC: the newest number of each kind, which a one-time yes to it belongs to.
    kinds: HashMap<(DeviceId, Seen), u64>,
    last: u64,
}

impl MirrorRuns {
    /// The number for what this device asks `peer` for now. Higher than any before, also than
    /// those from before the app was started again.
    pub(crate) fn ask(&mut self, peer: &DeviceId, session: u32) -> u64 {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| u64::try_from(since.as_micros()).unwrap_or(0));
        self.last = now.max(self.last + 1);
        let before = self.asked(peer, session);
        self.asked.insert((*peer, session), Asked { run: self.last, before });
        self.last
    }

    pub(crate) fn asked(&self, peer: &DeviceId, session: u32) -> Option<u64> {
        self.asked.get(&(*peer, session)).map(|asked| asked.run)
    }

    /// `peer` didn't take `run`: what was on before it still is.
    pub(super) fn not_taken(&mut self, peer: &DeviceId, session: u32, run: u64) {
        let place = (*peer, session);
        let Some(asked) = self.asked.get(&place).copied().filter(|asked| asked.run == run) else { return };
        match asked.before {
            Some(before) => self.asked.insert(place, Asked { run: before, before: None }),
            None => self.asked.remove(&place),
        };
    }

    /// Whether something newer than `run` was asked for: what's said about `run` changes nothing.
    pub(super) fn asked_since(&self, peer: &DeviceId, session: u32, run: Option<u64>) -> bool {
        matches!((self.asked(peer, session), run), (Some(asked), Some(run)) if asked > run)
    }

    /// Whether a stream with number `run` is what this device waits for. One without goes by
    /// what the app says, as before there were numbers.
    pub(super) fn waits_for(&self, peer: &DeviceId, session: u32, run: Option<u64>) -> bool {
        run.is_none() || self.asked(peer, session) == run
    }

    /// What this device asked for is over, up to `run`. False when something newer isn't.
    pub(crate) fn stop_asked(&mut self, peer: &DeviceId, session: u32, run: u64) -> bool {
        if self.asked_since(peer, session, Some(run)) {
            // A no to the newer one mustn't bring this back.
            if let Some(newer) = self.asked.get_mut(&(*peer, session)) {
                newer.before = newer.before.filter(|before| *before > run);
            }
            return false;
        }
        self.asked.remove(&(*peer, session));
        true
    }

    /// Whether `run`, which `peer` asked for as `seen`, was stopped or replaced before it began.
    /// So is a number that already stands for something else: it couldn't say what a stop is for.
    pub(super) fn is_past(&self, peer: &DeviceId, session: u32, run: u64, seen: Seen) -> bool {
        self.is_over(peer, session, run)
            || self.given.get(&(*peer, session)).is_some_and(|given| *given > run)
            || (session == mirror::SCREEN
                && self.kinds.iter().any(|((of, its), number)| of == peer && *its != seen && *number == run))
    }

    /// The newest of `peer` that this device took or asks its user about. As session 0 also after
    /// a lost connection, until `peer` stops it: it may still wait for the answer.
    pub(crate) fn given(&self, peer: &DeviceId, session: u32) -> Option<u64> {
        let last = || {
            let of_peer = |((of, _), number): (&(DeviceId, Seen), &u64)| (of == peer).then_some(*number);
            self.kinds.iter().filter_map(of_peer).max().filter(|_| session == mirror::SCREEN)
        };
        self.given.get(&(*peer, session)).copied().or_else(last)
    }

    pub(crate) fn is_over(&self, peer: &DeviceId, session: u32, run: u64) -> bool {
        self.over.get(&(*peer, session)).is_some_and(|over| *over >= run)
    }

    /// This device takes `run`, or asks its user about it. False when it's past already.
    pub(super) fn give(&mut self, peer: &DeviceId, session: u32, run: u64, seen: Seen) -> bool {
        if self.is_past(peer, session, run, seen) {
            return false;
        }
        self.given.insert((*peer, session), run);
        if session == mirror::SCREEN {
            self.kinds.insert((*peer, seen), run);
        }
        true
    }

    /// `peer` sees `seen` of this PC from now on. What it saw instead until now, if that's
    /// something else: a one-time yes to that ended with it.
    pub(super) fn begins(&mut self, peer: &DeviceId, run: u64) -> Option<Seen> {
        let seen = self.kinds.iter().find(|((of, _), number)| of == peer && **number == run)?.0.1;
        self.seen.insert(*peer, seen).filter(|before| *before != seen)
    }

    /// `peer` begins a mirroring of this PC with or without a number (`numbered`). True when what
    /// it replaces isn't known by its number, so the older guess has to do.
    pub(super) fn guesses(&mut self, peer: &DeviceId, numbered: bool) -> bool {
        if !numbered {
            self.seen.remove(peer);
        }
        !self.seen.contains_key(peer)
    }

    /// What `peer` asked for is over, up to `run`. False when something newer isn't.
    pub(crate) fn stop_given(&mut self, peer: &DeviceId, session: u32, run: u64) -> bool {
        let place = (*peer, session);
        let over = self.over.entry(place).or_default();
        *over = run.max(*over);
        if self.given.get(&place).is_some_and(|given| *given > run) {
            return false;
        }
        self.given.remove(&place);
        if session == mirror::SCREEN {
            self.seen.remove(peer);
        }
        true
    }

    /// The kinds whose newest view had a number up to `run`: a one-time yes to them is over.
    pub(super) fn yes_over(&mut self, peer: &DeviceId, run: u64) -> Vec<Seen> {
        self.kinds
            .extract_if(|(of, _), number| of == peer && *number <= run)
            .map(|((_, seen), _)| seen)
            .collect()
    }

    /// This PC's user said yes to `seen` once. The number of a view that's over already isn't that
    /// yes' own: a late stop up to it must not end it.
    pub(crate) fn new_yes(&mut self, peer: &DeviceId, seen: Seen) {
        let place = (*peer, seen);
        if self.kinds.get(&place).is_some_and(|run| self.is_over(peer, mirror::SCREEN, *run)) {
            self.kinds.remove(&place);
        }
    }

    /// Everything of `session` is over, in both directions.
    pub(crate) fn stop_all(&mut self, peer: &DeviceId, session: u32) {
        self.asked.remove(&(*peer, session));
        if let Some(given) = self.given.get(&(*peer, session)).copied() {
            self.stop_given(peer, session, given);
        }
    }

    /// Whatever `peer` was given has ended: the connection is gone, say. Its numbers start over
    /// with the next one, as its app may have been started again after its clock was put back.
    pub(super) fn given_ended(&mut self, peer: &DeviceId) {
        self.given.retain(|(of, _), _| of != peer);
        self.over.retain(|(of, _), _| of != peer);
        self.seen.remove(peer);
    }

    /// Unpaired.
    pub(crate) fn forget(&mut self, peer: &DeviceId) {
        self.given_ended(peer);
        self.asked.retain(|(of, _), _| of != peer);
        self.kinds.retain(|(of, _), _| of != peer);
    }
}

impl Shared {
    pub(crate) fn mirror_runs(&self) -> std::sync::MutexGuard<'_, MirrorRuns> {
        self.mirror_runs.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether this device and `peer` both go by the numbers.
    pub(crate) fn numbers_runs(&self, peer: &DeviceId) -> bool {
        self.we_offer(mirror::RUN) && peer_offers(self, peer, mirror::RUN)
    }

    /// Numbers `options` before they go to `peer`, unless the app did ([`Node::mirror_new_run`](crate::Node::mirror_new_run)).
    /// False when the app's number is past by now: that was stopped, or asked for again.
    pub(super) fn number(&self, peer: &DeviceId, options: &mut MirrorStart) -> bool {
        if !self.numbers_runs(peer) {
            options.run = None;
            return true;
        }
        let mut runs = self.mirror_runs();
        if options.run.is_some() {
            return runs.asked(peer, options.session) == options.run;
        }
        options.run = Some(runs.ask(peer, options.session));
        true
    }

    /// Ends a one-time yes to `seen`.
    pub(super) fn end_yes(&self, peer: &DeviceId, seen: Seen) {
        match seen {
            Seen::Screen => self.end_one_time_view(peer),
            Seen::Camera => {
                self.pc_camera_sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(peer);
            }
            Seen::Player => {}
        }
    }

    /// `peer` sees this PC as it asked with `run` from now on.
    pub(super) fn run_begins(&self, peer: &DeviceId, run: u64) {
        let before = self.mirror_runs().begins(peer, run);
        if let Some(before) = before {
            self.end_yes(peer, before);
        }
    }
}

/// `mirror.stop` with a number, from a device that goes by them as this one does.
pub(super) async fn stopped(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    env: &Envelope,
    stop: MirrorStop,
    run: u64,
) -> Result<()> {
    let peer = session.peer;
    let MirrorStop { session: mirroring, reason, shared: by_sharer, .. } = stop;
    let ends = if by_sharer {
        let ends = shared.mirror_runs().stop_asked(&peer, mirroring, run);
        shared.stop_showing_up_to(&peer, mirroring, Some(run));
        ends
    } else {
        shared.mirror_runs().stop_given(&peer, mirroring, run)
    };
    tracing::info!(
        peer = %peer.short(),
        session = mirroring,
        by_sharer,
        ends,
        with_reason = reason.is_some(),
        "the other device stopped a numbered mirroring"
    );
    if !by_sharer && mirroring == mirror::SCREEN {
        // Also when a newer one goes on: that one's yes is its own.
        let over = shared.mirror_runs().yes_over(&peer, run);
        for seen in over {
            shared.end_yes(&peer, seen);
        }
    }
    let ok = Envelope::empty(types::OK).reply_to(env.id);
    if !ends && by_sharer {
        return session.send(ok).await;
    }
    if !ends {
        // Something newer goes on, but it may be another thing than the question that's still up
        // about this one. The app compares the numbers, so it hears of every stop.
    } else if by_sharer {
        if let Some(reason) = reason.filter(|_| shared.we_offer(mirror::VIEW)) {
            shared.emit(NodeEvent::MirrorEnded { device: peer, session: mirroring, reason });
        }
        if mirroring == mirror::SCREEN {
            shared.pc_views.lock().unwrap_or_else(|e| e.into_inner()).remove(&peer);
        }
    } else {
        shared.remove_outgoing_mirror_session(&peer, mirroring);
        if mirroring == mirror::SCREEN {
            shared.pc_camera_views.lock().unwrap_or_else(|e| e.into_inner()).remove(&peer);
            crate::media::renew_watch(shared, &peer);
        }
    }
    // What this device sees of the other one goes on when only what it shows ended.
    if by_sharer || (ends && shared.mirror_runs().asked(&peer, mirroring).is_none()) {
        shared.emit(NodeEvent::Mirroring { device: peer, session: mirroring, on: false });
    }
    let platform = shared.platform.clone();
    let ordered = mirroring == mirror::SCREEN && platform.ordered_pc_mirror_control();
    let told =
        tokio::task::spawn_blocking(move || platform.mirror_run_stopped(&peer, mirroring, run, by_sharer));
    if ordered {
        // The next start must not be overtaken by this stop.
        let _ = told.await;
        return session.send(ok).await;
    }
    // Answered once it's over, for a viewer that opens the same window again then. Beside the
    // control stream, which waits for no app.
    let session = session.clone();
    tokio::spawn(async move {
        let _ = told.await;
        let _ = session.send(ok).await;
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PEER: DeviceId = DeviceId([1; 32]);
    const OTHER: DeviceId = DeviceId([2; 32]);
    const SCREEN: u32 = mirror::SCREEN;

    #[test]
    fn a_number_is_always_higher_than_the_last() {
        let mut runs = MirrorRuns::default();
        let first = runs.ask(&PEER, SCREEN);
        let elsewhere = runs.ask(&OTHER, 7);
        let second = runs.ask(&PEER, SCREEN);
        assert!(first < elsewhere && elsewhere < second);
        // The clock was put back.
        runs.last = u64::MAX - 5;
        assert_eq!(runs.ask(&PEER, SCREEN), u64::MAX - 4);
    }

    #[test]
    fn what_is_said_of_an_earlier_one_leaves_the_newer_alone() {
        let mut runs = MirrorRuns::default();
        let sound = runs.ask(&PEER, SCREEN);
        let screen = runs.ask(&PEER, SCREEN);
        assert!(runs.asked_since(&PEER, SCREEN, Some(sound)));
        assert!(!runs.stop_asked(&PEER, SCREEN, sound));
        assert!(!runs.waits_for(&PEER, SCREEN, Some(sound)), "its stream comes too late");
        assert!(runs.waits_for(&PEER, SCREEN, Some(screen)));
        assert!(runs.waits_for(&PEER, SCREEN, None), "a stream without a number goes by the app");
        assert!(runs.stop_asked(&PEER, SCREEN, screen));
        assert!(!runs.waits_for(&PEER, SCREEN, Some(screen)), "stopped");
        assert!(!runs.asked_since(&PEER, SCREEN, None));
    }

    #[test]
    fn a_no_to_the_newest_leaves_the_one_before_it() {
        let mut runs = MirrorRuns::default();
        let shown = runs.ask(&PEER, SCREEN);
        let refused = runs.ask(&PEER, SCREEN);
        runs.not_taken(&PEER, SCREEN, refused);
        assert_eq!(runs.asked(&PEER, SCREEN), Some(shown));
        // An answer that comes late changes nothing about the newest.
        let newest = runs.ask(&PEER, SCREEN);
        runs.not_taken(&PEER, SCREEN, shown);
        assert_eq!(runs.asked(&PEER, SCREEN), Some(newest));
    }

    #[test]
    fn a_no_to_the_newest_doesnt_bring_back_what_was_stopped() {
        let mut runs = MirrorRuns::default();
        let sound = runs.ask(&PEER, SCREEN);
        let screen = runs.ask(&PEER, SCREEN);
        assert!(!runs.stop_asked(&PEER, SCREEN, sound));
        runs.not_taken(&PEER, SCREEN, screen);
        assert_eq!(runs.asked(&PEER, SCREEN), None);
        assert!(!runs.waits_for(&PEER, SCREEN, Some(sound)));
        // A stop of one from before that says nothing about the one that's still on.
        let first = runs.ask(&PEER, SCREEN);
        let on = runs.ask(&PEER, SCREEN);
        let refused = runs.ask(&PEER, SCREEN);
        assert!(!runs.stop_asked(&PEER, SCREEN, first));
        runs.not_taken(&PEER, SCREEN, refused);
        assert_eq!(runs.asked(&PEER, SCREEN), Some(on));
    }

    #[test]
    fn a_stop_always_stops_whatever_order_the_messages_are_handled_in() {
        for session in [SCREEN, 4] {
            let mut runs = MirrorRuns::default();
            // The stop got ahead of its own start.
            assert!(runs.stop_given(&PEER, session, 10));
            assert!(runs.is_past(&PEER, session, 10, Seen::Screen) && runs.is_over(&PEER, session, 10));
            assert!(!runs.give(&PEER, session, 10, Seen::Screen));
            // One of 12 ends 11, which is on: what's older went with it.
            assert!(runs.give(&PEER, session, 11, Seen::Screen));
            assert!(runs.stop_given(&PEER, session, 12));
            assert!(!runs.give(&PEER, session, 12, Seen::Screen));
            // The next one begins, and a late stop of the last leaves it.
            assert!(runs.give(&PEER, session, 13, Seen::Screen));
            assert!(!runs.stop_given(&PEER, session, 12));
            assert!(!runs.is_over(&PEER, session, 13));
            // Two starts that changed places: the older one doesn't take the newer one's.
            assert!(
                runs.is_past(&PEER, session, 12, Seen::Screen)
                    && !runs.give(&PEER, session, 12, Seen::Screen)
            );
            // Everything ends, whatever its number.
            runs.stop_all(&PEER, session);
            assert!(!runs.give(&PEER, session, 13, Seen::Screen));
            assert!(runs.give(&PEER, session, 14, Seen::Screen));
        }
    }

    #[test]
    fn the_two_directions_and_other_sessions_and_devices_are_apart() {
        let mut runs = MirrorRuns::default();
        let asked = runs.ask(&PEER, SCREEN);
        assert!(runs.give(&PEER, SCREEN, asked + 1, Seen::Screen));
        assert!(runs.give(&PEER, 3, asked + 2, Seen::Screen));
        assert!(runs.give(&OTHER, SCREEN, asked + 3, Seen::Screen));
        assert!(runs.stop_given(&PEER, SCREEN, asked + 9));
        assert_eq!(runs.asked(&PEER, SCREEN), Some(asked), "what this device sees goes on");
        assert!(!runs.is_over(&PEER, 3, asked + 2) && !runs.is_over(&OTHER, SCREEN, asked + 3));
        assert!(runs.stop_asked(&PEER, SCREEN, asked));
        assert_eq!(runs.given.len(), 2);
    }

    #[test]
    fn a_one_time_yes_ends_with_its_own_view() {
        let mut runs = MirrorRuns::default();
        assert!(runs.give(&PEER, SCREEN, 1, Seen::Screen));
        assert_eq!(runs.begins(&PEER, 1), None);
        // Another screen of the same PC: the yes goes on with it, also past the first one's stop.
        assert!(runs.give(&PEER, SCREEN, 2, Seen::Screen));
        assert_eq!(runs.begins(&PEER, 2), None);
        assert!(!runs.stop_given(&PEER, SCREEN, 1));
        assert!(runs.yes_over(&PEER, 1).is_empty());
        // The webcam is asked for, and its user is asked: until it shows, the screen's yes stays.
        assert!(runs.give(&PEER, SCREEN, 3, Seen::Camera));
        assert_eq!(runs.begins(&PEER, 3), Some(Seen::Screen));
        assert_eq!(runs.begins(&PEER, 3), None, "said once");
        // The screen's stop comes late and takes only its own.
        assert!(!runs.stop_given(&PEER, SCREEN, 2));
        assert_eq!(runs.yes_over(&PEER, 2), [Seen::Screen]);
        assert!(runs.stop_given(&PEER, SCREEN, 3));
        assert_eq!(runs.yes_over(&PEER, 3), [Seen::Camera]);
    }

    #[test]
    fn a_new_yes_outlasts_the_late_stop_of_an_older_view() {
        let mut runs = MirrorRuns::default();
        assert!(runs.give(&PEER, SCREEN, 3, Seen::Camera));
        assert!(runs.give(&PEER, SCREEN, 4, Seen::Screen));
        // Ended here, which says nothing about a yes.
        runs.stop_all(&PEER, SCREEN);
        runs.new_yes(&PEER, Seen::Camera);
        assert!(runs.give(&PEER, SCREEN, 5, Seen::Screen));
        assert!(runs.stop_given(&PEER, SCREEN, 5));
        assert_eq!(runs.yes_over(&PEER, 5), [Seen::Screen]);
        // A yes to what's asked for now ends with that one's stop.
        assert!(runs.give(&PEER, SCREEN, 6, Seen::Camera));
        runs.new_yes(&PEER, Seen::Camera);
        assert!(runs.stop_given(&PEER, SCREEN, 6));
        assert_eq!(runs.yes_over(&PEER, 6), [Seen::Camera]);
    }

    #[test]
    fn a_no_after_a_lost_connection_still_has_its_number() {
        let mut runs = MirrorRuns::default();
        assert_eq!(runs.given(&PEER, SCREEN), None);
        assert!(runs.give(&PEER, SCREEN, 5, Seen::Screen));
        runs.given_ended(&PEER);
        assert_eq!(runs.given(&PEER, SCREEN), Some(5));
        assert_eq!((runs.given(&PEER, 3), runs.given(&OTHER, SCREEN)), (None, None));
        // Stopped there: nobody waits for an answer any more.
        assert!(runs.stop_given(&PEER, SCREEN, 5));
        runs.yes_over(&PEER, 5);
        assert_eq!(runs.given(&PEER, SCREEN), None);
    }

    #[test]
    fn a_number_stands_for_one_thing_only() {
        for (first, second) in [
            (Seen::Screen, Seen::Camera),
            (Seen::Screen, Seen::Player),
            (Seen::Camera, Seen::Screen),
            (Seen::Camera, Seen::Player),
        ] {
            let mut runs = MirrorRuns::default();
            assert!(runs.give(&PEER, SCREEN, 5, first));
            assert_eq!(runs.begins(&PEER, 5), None);
            assert!(runs.give(&PEER, SCREEN, 5, first), "the same once more is nothing new");
            assert!(!runs.give(&PEER, SCREEN, 5, second), "{second:?} under {first:?}'s number");
            // Also once the first isn't on any more, as its yes may still be there.
            runs.given_ended(&PEER);
            assert!(!runs.give(&PEER, SCREEN, 5, second));
            assert_eq!(runs.yes_over(&PEER, 5), [first]);
        }
    }

    #[test]
    fn what_a_numbered_view_replaces_is_guessed_only_when_its_number_isnt_known() {
        let mut runs = MirrorRuns::default();
        assert!(runs.guesses(&PEER, true), "nothing known yet: a view without a number, or none");
        assert!(runs.give(&PEER, SCREEN, 5, Seen::Screen));
        runs.begins(&PEER, 5);
        assert!(!runs.guesses(&PEER, true));
        // The switch for the screen went off while the webcam goes on.
        runs.given_ended(&PEER);
        assert!(runs.guesses(&PEER, true));
        // One without a number took its place: the number before says nothing any more.
        assert!(runs.give(&PEER, SCREEN, 6, Seen::Screen));
        runs.begins(&PEER, 6);
        assert!(runs.guesses(&PEER, false));
        assert!(runs.guesses(&PEER, true));
    }

    #[test]
    fn a_lost_connection_ends_what_was_given_and_unpairing_forgets_all() {
        let mut runs = MirrorRuns::default();
        let asked = runs.ask(&PEER, SCREEN);
        assert!(runs.give(&PEER, SCREEN, 5, Seen::Screen));
        runs.given_ended(&PEER);
        assert!(runs.given.is_empty() && runs.seen.is_empty());
        assert_eq!(runs.asked(&PEER, SCREEN), Some(asked), "its picture may come over the next connection");
        assert!(runs.stop_given(&PEER, SCREEN, 5));
        runs.given_ended(&PEER);
        assert!(runs.give(&PEER, SCREEN, 2, Seen::Screen), "its clock was put back meanwhile");
        runs.forget(&PEER);
        assert!(runs.asked.is_empty() && runs.over.is_empty() && runs.kinds.is_empty());
    }
}
