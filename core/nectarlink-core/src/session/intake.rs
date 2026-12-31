// SPDX-License-Identifier: MPL-2.0
//! How much a device takes in at once: the memory that messages hold while they're
//! handled ([`MessageMemory`]), and how many come through a second ([`Pace`]).

use std::{sync::Arc, time::Duration};

use nectarlink_protocol::{Envelope, messages::types};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::remote::TokenBucket;

/// The memory all requests that run beside their stream may hold together, over every
/// connection. One message can take half of it at most (`nectarlink_protocol`'s own limit).
/// The largest ones in use take well under 1 MiB: what's big comes as an answer, or on a
/// stream of its own, and is let go as soon as it's read.
const MEMORY: usize = 64 << 20;
/// What one permit stands for.
const UNIT: usize = 1024;

/// The memory requests hold while they run, one for the whole node.
pub(crate) struct MessageMemory(Arc<Semaphore>);

impl Default for MessageMemory {
    fn default() -> Self {
        MessageMemory(Arc::new(Semaphore::new(MEMORY / UNIT)))
    }
}

impl MessageMemory {
    /// Room for `env` until the permit is dropped, or `None` when there isn't any now.
    pub(super) fn take(&self, env: &Envelope) -> Option<OwnedSemaphorePermit> {
        let units = u32::try_from(env.memory().div_ceil(UNIT)).ok()?;
        self.0.clone().try_acquire_many_owned(units).ok()
    }
}

/// How many messages at once, and how many a second after that, one connection's control
/// stream takes at full speed. A phone that sends all it has after a long time away stays
/// below a quarter of the first (`a_busy_connection_stays_far_below_the_pace`).
const BURST: f64 = 2000.0;
const PER_SECOND: f64 = 500.0;
/// How long one over that waits before it's looked at again.
const STEP: Duration = Duration::from_millis(2);

/// Holds the control stream back when messages come faster than anything needs. They wait,
/// in their order, and none is dropped.
pub(super) struct Pace {
    bucket: TokenBucket,
    /// It's in the log, once for each connection.
    told: bool,
}

impl Pace {
    pub(super) fn new() -> Self {
        Pace { bucket: TokenBucket::new(BURST, PER_SECOND, std::time::Instant::now()), told: false }
    }

    /// Returns once the next message may be handled.
    pub(super) async fn next(&mut self) {
        while !self.bucket.take(std::time::Instant::now()) {
            if !self.told {
                self.told = true;
                tracing::warn!("messages come faster than they're taken; slowing them down");
            }
            tokio::time::sleep(STEP).await;
        }
    }
}

/// Whether messages of type `t` are outside the [`Pace`]: hands on a mouse, a keyboard or a
/// screen, and sound. They come as fast as the hardware reports, and one that waits is late.
pub(super) fn is_live(t: &str) -> bool {
    matches!(
        t,
        types::REMOTE_INPUT
            | types::MIRROR_INPUT
            | types::MIRROR_MOUSE
            | types::POINTER_MOVE
            | types::POINTER_MOTION
            | types::POINTER_ACT
            | types::AUDIO_PCM
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A request with `items` short texts in a field.
    fn request(items: usize) -> Envelope {
        let env = Envelope::new(types::LINK_OPEN, &vec!["a"; items]).unwrap();
        Envelope::from_cbor(&env.to_cbor()).unwrap()
    }

    #[test]
    fn requests_share_one_budget_and_give_their_part_back() {
        let memory = MessageMemory::default();
        let large = request(200_000);
        let each = large.memory();
        assert!(each > 4 << 20, "{each}");
        let mut held = Vec::new();
        while let Some(permit) = memory.take(&large) {
            held.push(permit);
        }
        assert!(held.len() >= 2, "two of the largest fit");
        assert!(held.len() * each <= MEMORY, "{} of {each}", held.len());
        // Another connection's large one waits for a turn, and it comes.
        held.pop();
        assert!(memory.take(&large).is_some());
    }

    #[test]
    fn everyday_requests_fit_beside_each_other_from_many_devices() {
        let memory = MessageMemory::default();
        // Every slot of eight devices, each with a page of IDs.
        let page = request(200);
        let held: Vec<_> = (0..8 * super::super::MAX_BACKGROUND_RPCS).map(|_| memory.take(&page)).collect();
        assert!(held.iter().all(Option::is_some));
        let used = held.len() * page.memory();
        assert!(used < MEMORY / 10, "{used}");
    }

    #[test]
    fn input_and_sound_are_outside_the_pace() {
        for t in [types::REMOTE_INPUT, types::POINTER_MOVE, types::MIRROR_INPUT, types::AUDIO_PCM] {
            assert!(is_live(t), "{t}");
        }
        for t in [types::HELLO_UPDATE, types::EVENT_DEVICE, types::CHAT_EDIT, types::DECK_LAYOUT, "new.one"] {
            assert!(!is_live(t), "{t}");
        }
    }

    #[test]
    fn what_comes_faster_than_the_pace_waits() {
        let start = std::time::Instant::now();
        let mut bucket = TokenBucket::new(BURST, PER_SECOND, start);
        assert!((0..BURST as usize).all(|_| bucket.take(start)));
        assert!(!bucket.take(start));
        assert!(bucket.take(start + STEP), "one more after a step");
        assert!(!bucket.take(start + STEP));
    }
}
