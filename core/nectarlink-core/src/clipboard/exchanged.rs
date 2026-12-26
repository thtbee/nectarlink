// SPDX-License-Identifier: MPL-2.0
//! The pictures that came from or went to another device in the last minutes,
//! so one never goes round (#1765).
//!
//! A platform's own check for what it wrote on the clipboard isn't enough:
//! another app (a clipboard manager, a phone link, a remote desktop) can put
//! the picture there again, as its own copy and in another format. So before
//! a picture is sent by itself, it's looked up here by what it shows:
//!
//! - One that came from a device isn't sent on, to anyone.
//! - One that went to a device isn't sent there again, until it hasn't been
//!   seen for a while. Copied again by hand after that, it goes. Each time it
//!   does the while gets longer, so even a slow loop comes to an end.
//!
//! When something else went to a device after a picture, the picture isn't on its
//! clipboard any more. Copied again then, it goes after a few seconds already.
//!
//! What the user sends is always sent. Nothing of a picture is kept but its
//! hash and a coarse grid of averages ([`Picture`]), in memory only,
//! and only of the last [`MAX_PICTURES`].

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use nectarlink_protocol::DeviceId;
use tokio::sync::RwLock;

use super::picture::Picture;

/// How long after it came, or was last seen here, a received picture isn't sent on.
const RECEIVED_QUIET: Duration = Duration::from_secs(2 * 60);
/// How long after it went to a device, or was last seen here, a picture isn't
/// sent there again: times how often it already went by itself.
const SENT_QUIET: Duration = Duration::from_secs(30);
/// The same for either, when that device got something else since. Other apps put
/// a picture back sooner than this.
const REPLACED_QUIET: Duration = Duration::from_secs(5);
/// After this long unseen, a picture is forgotten.
const FORGET: Duration = Duration::from_secs(10 * 60);
/// The most pictures remembered.
const MAX_PICTURES: usize = 8;
/// The most files one picture is known by.
const MAX_FILES: usize = 4;

/// A picture as it is on its way: the hash of its file, and what it shows
/// when that can be read.
#[derive(Debug, Clone)]
struct Copied {
    file: blake3::Hash,
    picture: Option<Arc<Picture>>,
}

/// When a picture last went to a device or was seen since, and how often it went.
#[derive(Debug, Clone, Copy)]
struct Sent {
    peer: DeviceId,
    seen: Instant,
    times: u32,
}

/// A remembered picture.
#[derive(Debug)]
struct Known {
    id: u64,
    files: Vec<blake3::Hash>,
    picture: Option<Arc<Picture>>,
    received: Option<Instant>,
    sent: Vec<Sent>,
}

impl Known {
    fn is(&self, copied: &Copied) -> bool {
        self.files.contains(&copied.file)
            || matches!(
                (&self.picture, &copied.picture),
                (Some(known), Some(copied)) if copied.shows_same(known) || copied.is_smaller_copy_of(known)
            )
    }

    fn last_seen(&self) -> Option<Instant> {
        self.sent.iter().map(|sent| sent.seen).chain(self.received).max()
    }
}

#[derive(Debug, Default)]
struct Memory {
    next_id: u64,
    /// The one seen last is at the back.
    pictures: VecDeque<Known>,
    /// What went to each device last: the ID of a picture, or `None` for text.
    last: HashMap<DeviceId, Option<u64>>,
}

impl Memory {
    /// The remembered picture `copied` shows, new or not, moved to the back.
    fn known(&mut self, copied: &Copied, now: Instant) -> &mut Known {
        self.pictures.retain(|known| {
            known.last_seen().is_some_and(|seen| now.saturating_duration_since(seen) < FORGET)
        });
        let found = self.pictures.iter().rposition(|known| known.is(copied));
        let mut known = found.and_then(|at| self.pictures.remove(at)).unwrap_or_else(|| {
            self.next_id += 1;
            Known {
                id: self.next_id,
                files: Vec::new(),
                picture: copied.picture.clone(),
                received: None,
                sent: Vec::new(),
            }
        });
        if !known.files.contains(&copied.file) {
            if known.files.len() == MAX_FILES {
                known.files.remove(0);
            }
            known.files.push(copied.file);
        }
        if self.pictures.len() == MAX_PICTURES {
            self.pictures.pop_front();
        }
        self.pictures.push_back(known);
        let last = self.pictures.len() - 1;
        &mut self.pictures[last]
    }

    fn received(&mut self, copied: &Copied, now: Instant) {
        self.known(copied, now).received = Some(now);
        // It may have gone to the others too, so what they have now isn't known.
        self.last.clear();
    }

    /// Text went to `peer`.
    fn sent_text(&mut self, peer: DeviceId) {
        self.last.insert(peer, None);
    }

    /// Notes that `copied` goes to `peer` and gives the picture's ID and what
    /// was noted before, or `None` when it shouldn't go. One the user sends
    /// (not `automatic`) always goes.
    fn send(
        &mut self,
        copied: &Copied,
        peer: DeviceId,
        automatic: bool,
        now: Instant,
    ) -> Option<(u64, Option<Sent>)> {
        let last = self.last.get(&peer).copied();
        let known = self.known(copied, now);
        let id = known.id;
        let noted = known.send(peer, automatic, last.is_some_and(|last| last != Some(id)), now)?;
        self.last.insert(peer, Some(id));
        Some((id, noted))
    }

    /// The send noted as (`id`, `peer`) didn't happen: back to `before`.
    fn not_sent(&mut self, id: u64, peer: DeviceId, before: Option<Sent>) {
        if self.last.get(&peer) == Some(&Some(id)) {
            self.last.remove(&peer);
        }
        if let Some(known) = self.pictures.iter_mut().find(|known| known.id == id) {
            known.sent.retain(|sent| sent.peer != peer);
            known.sent.extend(before);
        }
    }
}

impl Known {
    /// Notes that it goes to `peer`, whose clipboard got something else since when it's
    /// `replaced`, and gives what was noted before. `None` when it shouldn't go.
    fn send(
        &mut self,
        peer: DeviceId,
        automatic: bool,
        replaced: bool,
        now: Instant,
    ) -> Option<Option<Sent>> {
        let quiet = |usual| if replaced { REPLACED_QUIET } else { usual };
        if automatic
            && let Some(at) = &mut self.received
            && now.saturating_duration_since(*at) < quiet(RECEIVED_QUIET)
        {
            *at = now;
            return None;
        }
        let Some(sent) = self.sent.iter_mut().find(|sent| sent.peer == peer) else {
            self.sent.push(Sent { peer, seen: now, times: 1 });
            return Some(None);
        };
        let before = *sent;
        sent.seen = now;
        if !automatic {
            sent.times = 1;
            return Some(Some(before));
        }
        let quiet = quiet(SENT_QUIET).saturating_mul(before.times).min(FORGET);
        if now.saturating_duration_since(before.seen) < quiet {
            return None;
        }
        sent.times = before.times.saturating_add(1);
        Some(Some(before))
    }
}

/// The pictures exchanged lately (see the module).
#[derive(Debug, Default)]
pub(crate) struct Exchanged {
    memory: Mutex<Memory>,
    /// Held for reading while a received picture is being looked at: one about
    /// to be sent waits for it, since it can be that same picture.
    arriving: Arc<RwLock<()>>,
    /// Held while a picture is unpacked: one at a time.
    unpacking: Mutex<()>,
}

impl Exchanged {
    fn memory(&self) -> MutexGuard<'_, Memory> {
        self.memory.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Looks at a picture's file. Takes a while for a large one: on a blocking thread.
    fn look(&self, bytes: &[u8]) -> Copied {
        let file = blake3::hash(bytes);
        let known = self.memory().pictures.iter().rev().find(|known| known.files.contains(&file)).map(
            // The same file again: no need to unpack it.
            |known| known.picture.clone(),
        );
        if let Some(picture) = known {
            return Copied { file, picture };
        }
        let _one = self.unpacking.lock().unwrap_or_else(|e| e.into_inner());
        Copied { file, picture: Picture::read(bytes).map(Arc::new) }
    }

    /// Notes a picture that came from a device. Call it before the picture is
    /// put on the clipboard; it returns at once and looks at the picture meanwhile.
    pub(crate) async fn received(self: &Arc<Self>, bytes: Arc<Vec<u8>>) {
        let arriving = self.arriving.clone().read_owned().await;
        let exchanged = self.clone();
        tokio::task::spawn_blocking(move || {
            let copied = exchanged.look(&bytes);
            exchanged.memory().received(&copied, Instant::now());
            drop(arriving);
        });
    }

    /// Notes that a picture goes to `peer`, or gives `None` when it shouldn't:
    /// an `automatic` copy that came from a device or already went to `peer`.
    /// Dropping the [`Sending`] without [`Sending::done`] takes the note back.
    pub(crate) async fn sending(
        self: &Arc<Self>,
        peer: DeviceId,
        bytes: Arc<Vec<u8>>,
        automatic: bool,
    ) -> Option<Sending> {
        let exchanged = self.clone();
        let copied = tokio::task::spawn_blocking(move || exchanged.look(&bytes)).await.ok()?;
        drop(self.arriving.write().await);
        let (id, before) = self.memory().send(&copied, peer, automatic, Instant::now())?;
        Some(Sending { exchanged: self.clone(), id, peer, before, done: false })
    }

    /// Notes that text went to `peer`, so no picture is on its clipboard any more.
    pub(crate) fn sent_text(&self, peer: DeviceId) {
        self.memory().sent_text(peer);
    }

    /// Forgets every picture.
    pub(crate) fn clear(&self) {
        let mut memory = self.memory();
        memory.pictures.clear();
        memory.last.clear();
    }
}

/// A picture on its way to a device.
#[derive(Debug)]
pub(crate) struct Sending {
    exchanged: Arc<Exchanged>,
    id: u64,
    peer: DeviceId,
    before: Option<Sent>,
    done: bool,
}

impl Sending {
    /// It arrived, or waits in the send queue.
    pub(crate) fn done(mut self) {
        self.done = true;
    }
}

impl Drop for Sending {
    fn drop(&mut self) {
        if !self.done {
            self.exchanged.memory().not_sent(self.id, self.peer, self.before);
        }
    }
}

#[cfg(test)]
mod tests;
