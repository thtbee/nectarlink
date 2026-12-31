// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Conversations beyond the phone's latest [`THREADS`]: a page at a time as the user scrolls, or
//! the one with somebody, asked for by who it's with. Only a phone that offers it has them
//! (`sms.history`); the list of an older one ends where it always did.

use super::*;

pub(super) fn place_of(t: &SmsThread) -> SmsPlace {
    SmsPlace { date: t.date, id: t.id.clone() }
}

/// Whether `device` gives its older conversations.
pub(super) fn gives_older(device: DeviceId) -> bool {
    core_host::node().is_some_and(|node| node.peer_offers(device, nectarlink_core::SMS_HISTORY))
}

impl State {
    /// Whether the phone may have conversations after those listed. Fewer than asked for are all.
    pub(super) fn may_have_older(&self) -> bool {
        !self.threads_at_end && self.threads.len() >= THREADS as usize
    }

    /// Whether the page may ask for them now.
    pub(super) fn can_list_older(&self) -> bool {
        self.status == Status::Ready && self.may_have_older() && !self.older_threads_failed
    }

    /// Takes the phone's latest conversations. Older ones that were read stay after them.
    pub(super) fn set_first_page(&mut self, page: Vec<SmsThread>) {
        let before = std::mem::replace(&mut self.threads, page);
        if self.paged {
            if let Some(last) = self.threads.last().map(place_of) {
                self.add_after(&last, before);
            }
        } else if before.last().map(place_of) != self.threads.last().map(place_of) {
            // The end that was found was another list's: one may have dropped off this one.
            self.threads_at_end = false;
        }
        self.older_threads_failed = false;
        self.drop_listed_aside();
    }

    /// Adds those of `threads` that come after `last`, the end of the list, and aren't in it.
    fn add_after(&mut self, last: &SmsPlace, threads: Vec<SmsThread>) {
        let listed: HashSet<String> = self.threads.iter().map(|t| t.id.clone()).collect();
        let older = threads.into_iter().filter(|t| last.is_followed_by(t.date, &t.id));
        self.threads.extend(older.filter(|t| !listed.contains(&t.id)));
    }

    /// Takes the page read after `last`. An empty one says that was the end. `None` (and nothing
    /// changes) when the list no longer ends there.
    pub(super) fn take_older(&mut self, last: &SmsPlace, page: Vec<SmsThread>) -> Option<()> {
        if self.threads.last().map(place_of).as_ref() != Some(last) {
            return None;
        }
        self.threads_at_end = page.is_empty();
        self.paged |= !page.is_empty();
        self.add_after(last, page);
        self.drop_listed_aside();
        Some(())
    }

    /// Takes `older`, everything the phone has after `first`, the end of its first page, up to
    /// where they end; or all of it with `at_end`.
    pub(super) fn replace_older(&mut self, first: &SmsPlace, older: Vec<SmsThread>, at_end: bool) {
        let last = older.last().map_or_else(|| first.clone(), place_of);
        let before = std::mem::take(&mut self.threads);
        let (page, after): (Vec<_>, Vec<_>) =
            before.into_iter().partition(|t| !first.is_followed_by(t.date, &t.id));
        self.threads = page;
        self.add_after(first, older);
        if !at_end {
            self.add_after(&last, after);
        }
        self.threads_at_end = at_end;
        self.drop_listed_aside();
    }

    /// Keeps conversations that aren't in the list, as they are now.
    pub(super) fn know(&mut self, threads: Vec<SmsThread>) {
        for t in threads {
            self.aside.retain(|known| known.id != t.id);
            self.aside.push(t);
        }
        self.drop_listed_aside();
    }

    /// Lets go of what's known besides the list, but for the open conversation and those with a
    /// message found.
    pub(super) fn prune_aside(&mut self) {
        let (open, found) = (&self.thread, &self.search.found);
        self.aside.retain(|t| open.as_ref() == Some(&t.id) || found.iter().any(|f| f.thread == t.id));
    }

    fn drop_listed_aside(&mut self) {
        if !self.aside.is_empty() {
            let listed: HashSet<&str> = self.threads.iter().map(|t| t.id.as_str()).collect();
            self.aside.retain(|t| !listed.contains(t.id.as_str()));
        }
    }

    /// Who the user waits for the conversation of, when it isn't known and the phone may have it.
    pub(super) fn wanted_unlisted(&self) -> Option<Vec<String>> {
        let missing = self.wanted_thread().is_none() && self.may_have_older();
        self.wanted.clone().filter(|_| missing)
    }
}

/// Reads the conversations after those listed.
pub fn load_older_threads() {
    let Some(node) = core_host::node() else { return };
    let Some((device, generation, last)) = state(|s| {
        if s.loading_threads || !s.can_list_older() {
            return None;
        }
        let asked = (s.device?, s.generation, place_of(s.threads.last()?));
        s.loading_threads = true;
        Some(asked)
    }) else {
        return;
    };
    changed();
    core_host::spawn(async move {
        let result = node.sms_threads_before(device, last.clone(), THREADS).await;
        let (page, photos) = match result {
            Ok(mut page) => {
                drop_cleared_unread(&node, device, &mut page).await;
                let photos = take_photos(device, &mut page);
                (Some(page), photos)
            }
            Err(e) => {
                tracing::debug!(error = %e, "can't list older conversations");
                (None, HashMap::new())
            }
        };
        let came = page.as_ref().is_some_and(|page| !page.is_empty());
        let threads = state(|s| {
            if s.generation != generation {
                return None;
            }
            s.loading_threads = false;
            // Not asked for again and again: the next reload finds the rest.
            let Some(page) = page else {
                s.older_threads_failed = true;
                return None;
            };
            s.take_older(&last, page)?;
            s.photos.extend(photos);
            Some(s.threads.clone())
        });
        changed();
        // A chat that shows because its texts were too far down may be among these.
        if let Some(threads) = threads.filter(|_| came) {
            compare_chats(&node, device, &threads).await;
            READS.run(load_chat_threads);
        }
    });
}

/// Reads what's listed after `first`, the phone's latest conversations, again: one of them may be
/// gone from the phone.
pub(super) async fn read_older_again(
    node: &nectarlink_core::Node,
    device: DeviceId,
    generation: u64,
    number: u64,
    first: &[SmsThread],
) {
    let current = |s: &State| s.generation == generation && s.threads_from == number;
    let Some(first_end) = first.last().map(place_of) else { return };
    let listed = state(|s| if current(s) && s.paged { s.threads.len() } else { 0 });
    let mut last = first_end.clone();
    let mut older: Vec<SmsThread> = Vec::new();
    let mut photos = HashMap::new();
    let mut at_end = false;
    while !at_end && first.len() + older.len() < listed {
        let Ok(mut page) = node.sms_threads_before(device, last.clone(), OLDER_AGAIN).await else { return };
        drop_cleared_unread(node, device, &mut page).await;
        photos.extend(take_photos(device, &mut page));
        match page.last() {
            Some(end) => last = place_of(end),
            None => at_end = true,
        }
        older.extend(page);
    }
    if older.is_empty() && !at_end {
        return;
    }
    let taken = state(|s| {
        let current = current(s);
        if current {
            s.replace_older(&first_end, older, at_end);
            s.photos.extend(photos);
        }
        current
    });
    if taken {
        changed();
    }
}

/// How many are asked for at a time to read those listed again.
const OLDER_AGAIN: u32 = 100;

/// Asks the phone for the conversation the user waits for, if it isn't among those listed: a
/// text to a number from long ago goes on where it left off.
pub(super) async fn look_for_wanted(node: &nectarlink_core::Node, device: DeviceId, generation: u64) {
    if !node.peer_offers(device, nectarlink_core::SMS_HISTORY) {
        return;
    }
    let wanted = state(|s| if s.generation == generation { s.wanted_unlisted() } else { None });
    let Some(people) = wanted else { return };
    match node.sms_threads_with(device, people.clone()).await {
        Ok(mut threads) => {
            let photos = take_photos(device, &mut threads);
            state(|s| {
                if s.generation == generation && s.wanted.as_ref() == Some(&people) {
                    s.photos.extend(photos);
                    s.know(threads);
                }
            });
        }
        Err(e) => tracing::debug!(error = %e, "can't ask for a conversation"),
    }
}

/// [`look_for_wanted`] with the list already here, and what waits for its answer.
pub(super) fn find_wanted(device: DeviceId) {
    let Some(node) = core_host::node() else { return };
    let Some(generation) = state(|s| (s.device == Some(device)).then_some(s.generation)) else { return };
    // Else the list is on its way, and asks once it's here.
    if state(|s| s.threads.is_empty()) {
        return;
    }
    core_host::spawn(async move {
        look_for_wanted(&node, device, generation).await;
        if state(|s| s.generation == generation) {
            open_pending();
            release_link_body();
        }
    });
}
