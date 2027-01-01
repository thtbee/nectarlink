// SPDX-License-Identifier: MPL-2.0
//! Which clip is the newest, so an older one never lands on top of it. A picture has a
//! stream of its own and can take a minute, while a text copied after it arrives at once.
//!
//! - [`Outgoing`]: clips on their way to a device. A copied picture ends as soon as a newer
//!   clip goes there, and one that waited to be sent isn't when a newer one passed it.
//! - [`Incoming`]: clips from any device, numbered when they begin to arrive. One that's
//!   complete only after a newer clip was written stays off the clipboard. It also takes
//!   received pictures one at a time.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
};

use nectarlink_protocol::DeviceId;
use tokio::sync::{Notify, OwnedMutexGuard, OwnedSemaphorePermit, Semaphore};

use crate::clipboard_history::Began;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Something copied on this device ([`crate::Node::copied`]): its place among all that's
/// copied or sent here, and whether histories keep it.
#[derive(Debug, Clone, Copy)]
pub struct Copied {
    number: u64,
    /// When it was copied, in Unix milliseconds, as the send queue counts.
    at_ms: i64,
    pub(crate) began: Began,
    pub(crate) skip_local_history: bool,
    pub(crate) no_history: bool,
}

impl Copied {
    /// Its place among the clips that go to `peer`.
    pub(crate) fn turn(self, peer: DeviceId) -> Turn {
        Turn { peer, number: self.number, at_ms: self.at_ms }
    }
}

/// A clip's place among those that go to `peer`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Turn {
    peer: DeviceId,
    number: u64,
    /// When it was taken, in Unix milliseconds.
    at_ms: i64,
}

#[derive(Debug, Default)]
struct Latest {
    /// The newest clip that went, or waits to go.
    number: u64,
    /// When the newest one that arrived without waiting in the queue was sent.
    arrived_ms: i64,
}

/// The clips on their way to each device.
#[derive(Debug, Default)]
pub(crate) struct Outgoing {
    taken: AtomicU64,
    latest: Mutex<HashMap<DeviceId, Latest>>,
    newer: Notify,
}

impl Outgoing {
    /// The next place. Take it before anything that takes time, such as looking at a
    /// picture; it counts for others only once the clip goes ([`Self::goes`]).
    pub(crate) fn copied(&self, began: Began, skip_local_history: bool, no_history: bool) -> Copied {
        let number = self.taken.fetch_add(1, Ordering::Relaxed) + 1;
        Copied { number, at_ms: crate::now_unix_ms(), began, skip_local_history, no_history }
    }

    /// The next place, for a clip to `peer` alone.
    pub(crate) fn turn(&self, peer: DeviceId) -> Turn {
        let number = self.taken.fetch_add(1, Ordering::Relaxed) + 1;
        Turn { peer, number, at_ms: crate::now_unix_ms() }
    }

    /// The clip of `turn` goes out, or into the send queue: older pictures end.
    pub(crate) fn goes(&self, turn: Turn) {
        {
            let mut latest = lock(&self.latest);
            let latest = latest.entry(turn.peer).or_default();
            latest.number = latest.number.max(turn.number);
        }
        self.newer.notify_waiters();
    }

    /// The clip of `turn` arrived, without waiting in the queue.
    pub(crate) fn arrived(&self, turn: Turn) {
        let mut latest = lock(&self.latest);
        let latest = latest.entry(turn.peer).or_default();
        // One from a time when the clock was ahead no longer counts.
        let before = Some(latest.arrived_ms).filter(|ms| *ms <= crate::now_unix_ms()).unwrap_or_default();
        latest.arrived_ms = before.max(turn.at_ms);
    }

    /// Whether a newer clip than that of `turn` goes to the same device.
    pub(crate) fn is_replaced(&self, turn: Turn) -> bool {
        lock(&self.latest).get(&turn.peer).is_some_and(|latest| latest.number > turn.number)
    }

    /// Waits until [`Self::is_replaced`].
    pub(crate) async fn replaced(&self, turn: Turn) {
        loop {
            let newer = self.newer.notified();
            tokio::pin!(newer);
            // Registered before the look, so nothing in between is missed.
            newer.as_mut().enable();
            if self.is_replaced(turn) {
                return;
            }
            newer.await;
        }
    }

    /// Whether a clip queued for `peer` at `queued_ms` was passed by a newer one. One that
    /// arrived later than it is now says nothing: the clock was ahead then.
    pub(crate) fn passed(&self, peer: &DeviceId, queued_ms: i64) -> bool {
        let now = crate::now_unix_ms();
        lock(&self.latest).get(peer).is_some_and(|latest| (queued_ms + 1..=now).contains(&latest.arrived_ms))
    }

    /// A clip from `peer` is on this clipboard: older pictures on their way there end, or
    /// they'd replace what was copied there after them.
    pub(crate) fn received(&self, peer: DeviceId) {
        self.goes(self.turn(peer));
    }
}

/// The newest clip that arrived and was written.
#[derive(Debug, Default)]
pub(crate) struct Written {
    number: u64,
    /// The newest password and its number, until it's cleared. It stays when another clip
    /// comes after it: an app may put the password back, and its time still ends it.
    private: Option<(u64, Private)>,
}

/// Never prints the password (protocol v0 §11).
struct Private(String);

impl std::fmt::Debug for Private {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Private")
    }
}

impl Written {
    /// The clip of `number` is on the clipboard now. `private`: a password's text.
    pub(crate) fn set(&mut self, number: u64, private: Option<String>) {
        self.number = number;
        if let Some(text) = private {
            self.private = Some((number, Private(text)));
        }
    }
}

/// The clips that arrive here.
#[derive(Debug)]
pub(crate) struct Incoming {
    taken: AtomicU64,
    /// The newest clip on the clipboard. Held while one is written.
    written: Arc<tokio::sync::Mutex<Written>>,
    /// One picture at a time from each device, so one that stalls holds up only its own.
    arriving: Mutex<HashMap<DeviceId, Arc<Semaphore>>>,
    /// One complete picture at a time from all of them: unpacked, it takes many times the
    /// memory of its file.
    unpacking: Arc<Semaphore>,
}

impl Default for Incoming {
    fn default() -> Self {
        Self {
            taken: AtomicU64::new(0),
            written: Default::default(),
            arriving: Default::default(),
            unpacking: Arc::new(Semaphore::new(1)),
        }
    }
}

impl Incoming {
    /// The number of a clip that begins to arrive.
    pub(crate) fn number(&self) -> u64 {
        self.taken.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Waits until no other clip is being written, and gives the newest one's number.
    /// `None` when that's newer than `number`: this one stays off the clipboard. Once it's
    /// written, the caller says so ([`Written::set`]).
    pub(crate) async fn to_write(&self, number: u64) -> Option<OwnedMutexGuard<Written>> {
        let written = self.written.clone().lock_owned().await;
        (written.number < number).then_some(written)
    }

    /// Once `wait` is over, runs `clear` with the text of the password `number`, unless
    /// another password arrived since, the same one again included: that one has its own
    /// time. `clear` leaves anything else on the clipboard alone. On a blocking thread, and
    /// no clip is written meanwhile.
    pub(crate) fn clear_private_after(
        &self,
        number: u64,
        wait: impl Future<Output = ()> + Send + 'static,
        clear: impl FnOnce(&str) + Send + 'static,
    ) -> tokio::task::JoinHandle<()> {
        let written = self.written.clone();
        tokio::spawn(async move {
            wait.await;
            let mut written = written.lock_owned().await;
            if let Some((_, Private(text))) = written.private.take_if(|(of, _)| *of == number) {
                let _ = tokio::task::spawn_blocking(move || {
                    let _written = written;
                    clear(&text);
                })
                .await;
            }
        })
    }

    /// Waits for `peer`'s turn to send a picture. Its others wait unread, at most as many
    /// as it may have streams open.
    pub(crate) async fn arriving(&self, peer: DeviceId) -> Option<OwnedSemaphorePermit> {
        let one = lock(&self.arriving).entry(peer).or_insert_with(|| Arc::new(Semaphore::new(1))).clone();
        one.acquire_owned().await.ok()
    }

    /// Waits for the turn of a picture that's complete.
    pub(crate) async fn unpacking(&self) -> Option<OwnedSemaphorePermit> {
        self.unpacking.clone().acquire_owned().await.ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHONE: DeviceId = DeviceId([1; 32]);
    const TABLET: DeviceId = DeviceId([2; 32]);

    #[tokio::test]
    async fn a_newer_clip_replaces_an_older_one_for_the_same_device_only() {
        let clips = Outgoing::default();
        let (picture, other) = (clips.turn(PHONE), clips.turn(TABLET));
        clips.goes(picture);
        clips.goes(other);
        assert!(!clips.is_replaced(picture), "not by itself");
        let text = clips.turn(PHONE);
        assert!(!clips.is_replaced(picture), "only once it goes");
        clips.goes(text);
        clips.replaced(picture).await;
        assert!(!clips.is_replaced(text) && !clips.is_replaced(other));
        // An older one that only gets to go now changes nothing.
        clips.goes(picture);
        assert!(!clips.is_replaced(text) && clips.is_replaced(picture));
    }

    #[tokio::test]
    async fn a_waiting_look_hears_of_the_newer_clip() {
        let clips = Arc::new(Outgoing::default());
        let picture = clips.turn(PHONE);
        let waits = tokio::spawn({
            let clips = clips.clone();
            async move { clips.replaced(picture).await }
        });
        tokio::task::yield_now().await;
        clips.goes(clips.turn(TABLET));
        clips.goes(clips.turn(PHONE));
        waits.await.unwrap();
    }

    #[test]
    fn a_clip_that_waited_is_passed_only_by_one_that_arrived_after_it() {
        let clips = Outgoing::default();
        let direct = Turn { peer: PHONE, number: 1, at_ms: 1_000 };
        clips.goes(direct);
        assert!(!clips.passed(&PHONE, 900), "it may not arrive");
        clips.arrived(direct);
        assert!(clips.passed(&PHONE, 900));
        assert!(!clips.passed(&PHONE, 1_100) && !clips.passed(&TABLET, 900));
        // The clock was an hour ahead when this one went.
        let ahead = crate::now_unix_ms() + 3_600_000;
        clips.arrived(Turn { peer: TABLET, number: 2, at_ms: ahead });
        assert!(!clips.passed(&TABLET, crate::now_unix_ms()));
    }

    #[test]
    fn a_clip_from_a_device_ends_the_pictures_on_their_way_there() {
        let clips = Outgoing::default();
        let (picture, other) = (clips.turn(PHONE), clips.turn(TABLET));
        clips.goes(picture);
        clips.goes(other);
        clips.received(PHONE);
        assert!(clips.is_replaced(picture) && !clips.is_replaced(other));
        assert!(!clips.is_replaced(clips.turn(PHONE)), "what's copied from now on goes");
    }

    #[tokio::test]
    async fn a_clip_that_is_complete_too_late_isnt_written() {
        let clips = Incoming::default();
        let (picture, text) = (clips.number(), clips.number());
        clips.to_write(text).await.expect("the newest").set(text, None);
        assert!(clips.to_write(picture).await.is_none());
        // One that couldn't be written holds nothing up.
        let (failed, next) = (clips.number(), clips.number());
        drop(clips.to_write(next).await.expect("newer"));
        assert!(clips.to_write(failed).await.is_some());
    }

    #[tokio::test]
    async fn a_password_is_cleared_once_unless_a_newer_one_came() {
        let clips = Incoming::default();
        let cleared = Arc::new(Mutex::new(Vec::new()));
        let write = async |private: Option<&str>| {
            let number = clips.number();
            clips.to_write(number).await.expect("the newest").set(number, private.map(str::to_owned));
            number
        };
        let clear = async |number: u64| {
            let cleared = cleared.clone();
            let task = clips.clear_private_after(number, std::future::ready(()), move |text| {
                lock(&cleared).push(text.to_owned());
            });
            task.await.unwrap();
        };
        // Copied twice: the first one's time doesn't end the second.
        let (first, second) = (write(Some("hunter2")).await, write(Some("hunter2")).await);
        clear(first).await;
        assert!(lock(&cleared).is_empty());
        clear(second).await;
        assert_eq!(*lock(&cleared), ["hunter2"]);
        clear(second).await;
        assert_eq!(lock(&cleared).len(), 1);
        // A text came after it, and an app may have put the password back since.
        let password = write(Some("hunter2")).await;
        write(None).await;
        clear(password).await;
        assert_eq!(lock(&cleared).len(), 2);
        assert!(!format!("{clips:?}").contains("hunter2"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_device_that_stalls_holds_up_only_its_own_pictures() {
        let clips = Incoming::default();
        let a_minute = std::time::Duration::from_secs(60);
        let stalled = clips.arriving(PHONE).await.unwrap();
        assert!(tokio::time::timeout(a_minute, clips.arriving(PHONE)).await.is_err(), "the next one waits");
        assert!(clips.arriving(TABLET).await.is_some());
        drop(stalled);
        assert!(clips.arriving(PHONE).await.is_some());

        let one = clips.unpacking().await.unwrap();
        assert!(tokio::time::timeout(a_minute, clips.unpacking()).await.is_err(), "one at a time");
        drop(one);
        assert!(clips.unpacking().await.is_some());
    }
}
