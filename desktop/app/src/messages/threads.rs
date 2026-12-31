// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Shows `device`'s messages (again: reloads).
pub fn open_device(device: DeviceId) {
    let same = state(|s| {
        let same = s.device == Some(device);
        s.select_phone(device);
        same
    });
    if !same {
        changed();
    }
    refresh_threads();
}

/// `device`'s chat conversations from the store, newest first, minus what was
/// deleted here and the chats that are texts in the list already ([`without_texts`]).
/// A deleted one that comes back (the app repeats its recent messages in the next
/// notification) counts as unread only what is newer.
pub(crate) fn chat_threads_of(node: &nectarlink_core::Node, device: DeviceId) -> Vec<ChatThreadRecord> {
    let chats = as_read_here(node, device, node.chat_threads(device));
    let (open, last, listed): (Option<String>, Option<i64>, HashSet<String>) = state(|s| {
        if s.device == Some(device) {
            let last = if s.threads_at_end { None } else { last_listed(s.threads.iter().map(|t| t.date)) };
            (s.thread.clone(), last, s.threads.iter().map(|t| t.id.clone()).collect())
        } else {
            Default::default()
        }
    });
    without_texts(device, chats, open.as_deref(), last, |thread| listed.contains(thread))
}

/// The date of the last conversation in a list with these `dates`, if the phone may have more
/// of them: a list shorter than asked for has every one.
pub(crate) fn last_listed(dates: impl ExactSizeIterator<Item = i64>) -> Option<i64> {
    (dates.len() >= THREADS as usize).then(|| dates.min()).flatten()
}

/// [`chat_threads_of`] without pictures, for the badges, which count the texts of `counted`,
/// a list whose end is at `last` ([`last_listed`]).
pub(crate) fn chat_threads_to_count(
    node: &nectarlink_core::Node,
    device: DeviceId,
    last: Option<i64>,
    counted: impl Fn(&str) -> bool,
) -> Vec<ChatThreadRecord> {
    let chats = as_read_here(node, device, node.chat_threads_without_pictures(device));
    without_texts(device, chats, None, last, counted)
}

/// `threads` with what was deleted here taken out of their unread counts.
fn as_read_here(
    node: &nectarlink_core::Node,
    device: DeviceId,
    mut threads: Vec<ChatThreadRecord>,
) -> Vec<ChatThreadRecord> {
    let local = messages_local::read(device);
    if threads.iter().any(|t| local.cleared_at(&t.thread_id).is_some()) {
        for t in &mut threads {
            if let Some(at) = local.cleared_at(&t.thread_id).filter(|at| t.updated_ms > *at && t.unread > 0) {
                let newer = node
                    .chat_messages(device, &t.thread_id, PAGE)
                    .iter()
                    .filter(|m| !m.self_sent && m.time_ms > at)
                    .count();
                t.unread = t.unread.min(u32::try_from(newer).unwrap_or(u32::MAX));
            }
        }
    }
    // A newer message ends what deleting the latest one blanked. The store
    // has every chat, so what was kept for those it no longer has goes; not
    // from an empty list, which is also what a failed read gives.
    let complete = !threads.is_empty();
    messages_local::update(device, |l| {
        l.reconcile(threads.iter().map(|t| (t.thread_id.as_str(), t.updated_ms)), true, complete, now_ms())
    });
    threads
}

/// The received texts after `at` among a conversation's latest messages
/// (`received`: their dates), at most `unread`.
pub(super) fn unread_after(unread: u32, at: i64, received: impl IntoIterator<Item = i64>) -> u32 {
    let newer = received.into_iter().filter(|date| *date > at).count();
    unread.min(u32::try_from(newer).unwrap_or(u32::MAX))
}

/// Takes the texts a deletion here hid out of each conversation's unread
/// count: one deleted here that comes back with a newer text counts only the
/// texts received after the deletion, not those the phone still has unread
/// from before.
pub(crate) async fn drop_cleared_unread(
    node: &nectarlink_core::Node,
    device: DeviceId,
    threads: &mut [SmsThread],
) {
    let local = messages_local::read(device);
    for t in threads.iter_mut() {
        let Some(at) = local.cleared_at(&t.id).filter(|at| t.date > *at && t.unread > 0) else { continue };
        t.unread = match node.sms_messages(device, t.id.clone(), None, UNREAD_LOOKBACK).await {
            Ok(messages) => {
                unread_after(t.unread, at, messages.iter().filter(|m| !m.outgoing).map(|m| m.date))
            }
            // At least the text that brought it back.
            Err(_) => t.unread.min(1),
        };
    }
}

/// Synchronously refreshes persisted `MessagingStyle` chat threads from SQLite.
pub fn load_chat_threads() {
    let Some((device, generation)) = state(|s| s.device.map(|d| (d, s.generation))) else { return };
    let Some(node) = core_host::node() else { return };
    let chat_threads = chat_threads_of(&node, device);
    let (photos, app_icons) = save_chat_assets(device, &chat_threads);
    // Another phone was picked meanwhile: what was read here is for the old one.
    let open_chat = state(|s| {
        if s.generation != generation {
            return Err(());
        }
        s.chat_threads = chat_threads;
        s.photos.extend(photos);
        s.app_icons.extend(app_icons);
        if has_visible_chats(s) && matches!(s.status, Status::Idle | Status::Loading) {
            s.status = Status::Ready;
        }
        if !s.app_filter.is_empty()
            && s.app_filter != "sms"
            && !s.chat_threads.iter().any(|ct| ct.app == s.app_filter)
        {
            s.app_filter.clear();
        }
        Ok(s.thread.clone().filter(|t| t.starts_with("chat:")))
    });
    let Ok(open_chat) = open_chat else { return };
    if let Some(thread) = open_chat {
        // Not while the window is minimized: then it counts until it's looked at.
        if on_screen() {
            let _ = node.mark_chat_thread_read(device, &thread);
        }
        let msgs = node.chat_messages(device, &thread, PAGE);
        let refreshed = chat_threads_of(&node, device);
        state(|s| {
            if s.generation != generation {
                return;
            }
            s.chat_threads = refreshed;
            if s.thread.as_deref() == Some(&thread) {
                set_chat_messages(s, &thread, msgs);
            }
        });
    }
    changed();
}

/// Reads the phone's latest conversations again. Older ones listed stay as they were.
pub fn load_threads() {
    read_threads(false);
}

/// Reads every conversation listed again: also an older one may be gone from the phone.
pub(super) fn refresh_threads() {
    read_threads(true);
}

fn read_threads(whole: bool) {
    static LISTS: AtomicU64 = AtomicU64::new(1);
    load_chat_threads();
    let Some((device, generation)) = state(|s| {
        if s.threads.is_empty() && !has_visible_chats(s) {
            s.status = Status::Loading;
        }
        s.threads_error = None;
        s.device.map(|d| (d, s.generation))
    }) else {
        return;
    };
    changed();
    let Some(node) = core_host::node() else { return };
    let number = LISTS.fetch_add(1, Ordering::Relaxed);
    core_host::spawn(async move {
        let mut result = node.sms_threads(device, THREADS).await;
        if let Ok(threads) = &mut result {
            drop_cleared_unread(&node, device, threads).await;
        }
        let photos = match &mut result {
            Ok(threads) => take_photos(device, threads),
            Err(_) => HashMap::new(),
        };
        let listed = result.as_ref().ok().cloned();
        // Which SIMs it texts from, unless that's known.
        let sims = if result.is_ok() && !state(|s| s.sims_loaded) {
            match node.sms_sims(device).await {
                Ok(sims) => Some(sims),
                Err(e) => {
                    tracing::debug!(error = %e, "can't list the phone's SIMs for texts");
                    None
                }
            }
        } else {
            None
        };
        let current = state(|s| {
            if s.generation != generation {
                return false;
            }
            if let Some(sims) = sims {
                s.sims = sims;
                s.sims_loaded = true;
            }
            if !s.list_is_newest(number) {
                return false;
            }
            match result {
                Ok(threads) => {
                    // A newer message ends what deleting the latest one blanked. A
                    // list shorter than asked for has every conversation, so what
                    // was kept for those the phone no longer has goes.
                    let complete = !threads.is_empty() && threads.len() < THREADS as usize;
                    messages_local::update(device, |l| {
                        l.reconcile(
                            threads.iter().map(|t| (t.id.as_str(), t.date)),
                            false,
                            complete,
                            now_ms(),
                        );
                    });
                    s.set_first_page(threads);
                    s.threads_from = number;
                    s.threads_error = None;
                    s.photos.extend(photos);
                    s.status = Status::Ready;
                }
                Err(e) => {
                    tracing::debug!(error = %e, "can't list conversations");
                    note_unlisted(s, e);
                }
            }
            true
        });
        changed();
        // Without the texts, a chat that waited for them is all there is.
        if state(|s| s.generation == generation && s.threads_error.is_some()) {
            READS.run(|| {
                load_chat_threads();
                state(|s| {
                    if s.threads_error.is_some() && has_visible_chats(s) {
                        s.status = Status::Ready;
                    }
                });
                changed();
            });
        }
        look_for_wanted(&node, device, generation).await;
        open_pending();
        release_link_body();
        mark_open_read();
        drop_sent(&node, device).await;
        if let Some(first) = listed.as_ref().filter(|_| whole && current) {
            read_older_again(&node, device, generation, number, first).await;
        }
        // Last: it can take many requests, one after the other, and nothing waits for it.
        if let Some(threads) = listed
            && current
            && state(|s| s.generation == generation)
        {
            compare_chats(&node, device, &threads).await;
        }
    });
}

/// Contact photos as files, for QML, instead of with each conversation: there can be thousands.
pub(super) fn take_photos(device: DeviceId, threads: &mut [SmsThread]) -> HashMap<String, PathBuf> {
    let photos = save_photos(device, threads);
    threads.iter_mut().for_each(|t| t.photo = None);
    photos
}

fn save_photos(device: DeviceId, threads: &[SmsThread]) -> HashMap<String, PathBuf> {
    let dir = files_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return HashMap::new();
    }
    threads
        .iter()
        .filter_map(|t| {
            let photo = t.photo.as_ref().filter(|p| crate::icons::is_picture(p))?;
            let path = dir.join(format!(
                "sms-{:016x}.jpg",
                crate::photos::fingerprint(&format!("{device} {}", t.id))
                    ^ crate::photos::fingerprint_bytes(photo)
            ));
            if !path.exists() {
                std::fs::write(&path, photo).ok()?;
            }
            Some((t.id.clone(), path))
        })
        .collect()
}

/// Saves chat conversation avatars and app icons to disk for QML `RoundedImage`.
fn save_chat_assets(
    device: DeviceId,
    threads: &[ChatThreadRecord],
) -> (HashMap<String, PathBuf>, HashMap<String, PathBuf>) {
    let dir = files_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return (HashMap::new(), HashMap::new());
    }
    let mut photos = HashMap::new();
    let mut app_icons = HashMap::new();
    for t in threads {
        if let Some(avatar) = t.avatar.as_ref().filter(|b| crate::icons::is_picture(b)) {
            let ext = if avatar.starts_with(b"\x89PNG") { "png" } else { "jpg" };
            let path = dir.join(format!(
                "chat-avatar-{:016x}.{ext}",
                crate::photos::fingerprint(&format!("{device} {}", t.thread_id))
                    ^ crate::photos::fingerprint_bytes(avatar)
            ));
            let already_valid =
                path.is_file() && std::fs::metadata(&path).is_ok_and(|m| m.len() == avatar.len() as u64);
            if already_valid || std::fs::write(&path, avatar).is_ok() {
                photos.insert(t.thread_id.clone(), path);
            }
        }
        if !app_icons.contains_key(&t.app)
            && let Some(icon) = t.app_icon.as_ref().filter(|b| crate::icons::is_picture(b))
        {
            let path = dir.join(format!(
                "chat-app-{:016x}.png",
                crate::photos::fingerprint(&format!("{device} {}", t.app))
                    ^ crate::photos::fingerprint_bytes(icon)
            ));
            let already_valid =
                path.is_file() && std::fs::metadata(&path).is_ok_and(|m| m.len() == icon.len() as u64);
            if already_valid || std::fs::write(&path, icon).is_ok() {
                app_icons.insert(t.app.clone(), path);
            }
        }
    }
    (photos, app_icons)
}

/// Opens a conversation: its latest messages.
pub fn open_thread(thread: String) {
    open_at(thread, None);
}

/// Opens a conversation: its latest messages, or those around `at`, one of them.
pub(super) fn open_at(thread: String, at: Option<SmsFound>) {
    let is_chat = thread.starts_with("chat:");
    // What came in while the one before was open was read there.
    let noted = if on_screen() { note_open_seen() } else { None };
    let (device, seen, left) = state(|s| {
        let left = s.thread.clone().filter(|t| *t != thread);
        // The notification it's opened for still has its message to show.
        let shown = s.notification.take().filter(|n| n.thread.as_ref() == Some(&thread));
        s.moved();
        s.notification = shown;
        s.compose_to = None;
        s.compose_name = None;
        s.compose_body = None;
        if s.thread.as_deref() != Some(&thread) {
            s.leave_thread();
            s.thread = Some(thread.clone());
            if let Some(at) = s.recent.iter().position(|(t, _)| *t == thread) {
                s.messages = s.recent.remove(at).1;
            }
        }
        s.show_at(at);
        // At a found message, what's new isn't read yet.
        let date = s.conversation(&thread).map(|t| t.date).filter(|_| s.shows_newest());
        (s.device, date.and_then(|date| note_seen(s, &thread, date)), left)
    });
    save_noted(seen.or(noted));
    // Opened: no longer marked unread.
    if let Some(device) = device {
        messages_local::update(device, |l| l.clear_unread(&thread));
    }
    if is_chat {
        if let (Some(device), Some(node)) = (device, core_host::node()) {
            let _ = node.mark_chat_thread_read(device, &thread);
            let msgs = node.chat_messages(device, &thread, PAGE);
            let refreshed = chat_threads_of(&node, device);
            state(|s| {
                s.chat_threads = refreshed;
                if s.thread.as_deref() == Some(&thread) {
                    set_chat_messages(s, &thread, msgs);
                }
            });
        }
        changed();
    } else {
        left_chat(device, left.as_deref());
        changed();
        load_messages(None);
        mark_open_read();
    }
    crate::badges::publish();
}

/// Opens an existing 1-on-1 conversation with `number` on `device`, or starts
/// a new one with `number` pre-filled.
pub fn start_chat(device: DeviceId, number: String, name: String) {
    let number = number.trim().to_owned();
    if number.is_empty() {
        return;
    }
    let name = name.trim().to_owned();
    let existing = state(|s| select_chat(s, device, number, name));
    if let Some(thread) = existing {
        open_thread(thread);
    } else {
        changed();
    }
    load_threads();
}

/// The conversation with `number` on `device`, or a new message to it, whose conversation is
/// offered once it's listed.
pub(super) fn select_chat(s: &mut State, device: DeviceId, number: String, name: String) -> Option<String> {
    s.compose_body = None;
    s.select_phone(device);
    s.moved();
    let found = conversation_with_person(s.known_threads(), &number, &name);
    if found.is_none() {
        // A picture for whoever was open isn't for this number.
        s.leave_thread();
        s.wanted = Some(vec![number.clone()]);
        s.wanted_name.clone_from(&name);
        s.compose_to = Some(number.clone());
        s.compose_name = (!name.is_empty() && name != number).then_some(name);
    } else {
        s.compose_to = None;
        s.compose_name = None;
    }
    found
}

/// The phone a clicked text link starts on (#1057), by its place in the
/// device list: the one shown (`shown`) when Messages can text from it and
/// it's connected, else the first such phone, else the one shown or the
/// first that Messages can text from at all. `None` when none can.
pub(crate) fn link_phone(shown: i32) -> Option<(usize, DeviceId)> {
    core_host::host().hub.read(|s| {
        let phones: Vec<(bool, bool)> = s
            .devices
            .iter()
            .map(|d| (sms_available(s, d.id), matches!(d.link, LinkState::Online { .. })))
            .collect();
        pick_link_phone(usize::try_from(shown).ok(), &phones).map(|i| (i, s.devices[i].id))
    })
}

/// [`link_phone`]'s choice among `phones`, each `(can text, connected)`.
pub(super) fn pick_link_phone(shown: Option<usize>, phones: &[(bool, bool)]) -> Option<usize> {
    let fits =
        |i: usize, connected: bool| phones.get(i).is_some_and(|&(texts, on)| texts && (on || !connected));
    let first = |connected: bool| (0..phones.len()).find(|&i| fits(i, connected));
    shown
        .filter(|&i| fits(i, true))
        .or_else(|| first(true))
        .or_else(|| shown.filter(|&i| fits(i, false)))
        .or_else(|| first(false))
}

/// Starts a text from a clicked link (#1057) on `device`: the conversation
/// with exactly those numbers when there is one, else a new message to them,
/// with the link's text in the box. Nothing is sent: the user sends it.
pub fn start_from_link(device: DeviceId, to: Vec<String>, body: Option<String>) {
    if to.is_empty() {
        return;
    }
    open_device(device);
    let has_older = gives_older(device);
    // Under the one lock, so a list that comes in meanwhile is either seen
    // here or finds what's left for it.
    let (existing, body) = state(|s| {
        s.compose_body = None;
        s.moved();
        let existing = conversation_with(s.known_threads(), &to);
        if existing.is_none() {
            s.leave_thread();
            s.compose_to = Some(to.join(","));
            s.compose_name = None;
            // Offered once it's listed, if it's there.
            s.wanted = Some(to);
        }
        // The text goes in the box now when it's known where; else once the list is in.
        let body = body.filter(|body| {
            let now = existing.is_some() || (!s.threads.is_empty() && !(has_older && s.may_have_older()));
            if !now {
                s.link_body = Some(body.clone());
            }
            now
        });
        (existing, body)
    });
    match &existing {
        Some(thread) => open_thread(thread.clone()),
        // The list may be in already, without it: then it's asked for by who it's with.
        None => find_wanted(device),
    }
    if body.is_some() {
        state(|s| {
            // Not if another conversation was opened in between.
            if s.device == Some(device) && s.thread == existing {
                s.compose_body = body;
            }
        });
    }
    changed();
}

/// Puts a clicked link's waiting text in the new message once the conversations are listed (or
/// can't be) and the one it's for isn't among them. If it is, the text goes with it
/// ([`open_arrived`]).
pub(super) fn release_link_body() {
    if state(State::release_link_body) {
        changed();
    }
}

impl State {
    pub(super) fn release_link_body(&mut self) -> bool {
        if self.arrived.is_some() || self.link_body.is_none() {
            return false;
        }
        self.compose_body = self.link_body.take();
        true
    }

    /// Hands over who a new message starts with, once: applied again later, it would put them
    /// back in place of whoever was picked since.
    pub(super) fn take_compose(&mut self, device: DeviceId) -> Option<(String, String)> {
        if self.device != Some(device) || self.thread.is_some() {
            return None;
        }
        let to = self.compose_to.take()?;
        Some((to, self.compose_name.take().unwrap_or_default()))
    }
}

/// Who the page starts a new message with on `device`, and their name: from Calls, Contacts
/// or a link. Once only.
pub fn take_compose(device: DeviceId) -> Option<(String, String)> {
    let taken = state(|s| s.take_compose(device));
    if taken.is_some() {
        changed();
    }
    taken
}

/// Hands the page the text a clicked link starts the message with, once.
pub fn take_compose_body() -> String {
    let body = state(|s| s.compose_body.take());
    if body.is_some() {
        changed();
    }
    body.unwrap_or_default()
}

/// Returns cached `(display_name, address_or_app, thread_id)` triples for
/// `device` synchronously (0 ms) for the Command Palette, and triggers
/// background thread loading if not yet cached.
pub fn palette_recipients(device: DeviceId) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let local = messages_local::read(device);
    let should_load_sms = state(|s| {
        if s.device == Some(device) {
            for t in s.threads.iter().filter(|t| !local.thread_hidden(&t.id, t.date)) {
                let title = title_of(t);
                let addr = t.addresses.first().cloned().unwrap_or_default();
                out.push((title, addr, t.id.clone()));
            }
            s.threads.is_empty() && s.status != Status::Loading
        } else if s.device.is_none() {
            s.select_phone(device);
            true
        } else {
            false
        }
    });
    if let Some(node) = core_host::node() {
        for ct in chat_threads_of(&node, device)
            .into_iter()
            .filter(|t| !local.thread_hidden(&t.thread_id, t.updated_ms))
        {
            let app_label = if ct.app_name.trim().is_empty() { ct.app } else { ct.app_name };
            out.push((ct.title, app_label, ct.thread_id));
        }
    }
    if should_load_sms {
        load_threads();
    }
    out
}

/// Opens a specific SMS or chat thread on `device` from the Command Palette.
pub fn open_thread_from_palette(device: DeviceId, thread_id: &str) {
    let thread_id = thread_id.trim();
    if thread_id.is_empty() {
        return;
    }
    open_device(device);
    open_thread(thread_id.to_owned());
}

/// The open conversation's older messages.
pub fn load_older() {
    let request = state(|s| {
        if s.loading_older || !s.more {
            return None;
        }
        let device = s.device?;
        let thread = s.thread.as_ref().filter(|t| !t.starts_with("chat:"))?.clone();
        let before = s.messages.last().map(|m| m.date)?;
        s.older_load = s.older_load.wrapping_add(1);
        s.loading_older = true;
        Some((device, thread, s.generation, before, s.older_load))
    });
    if let Some((device, thread, generation, before, token)) = request {
        changed();
        load_messages_for(device, thread, generation, Some((before, token)));
    }
}

/// The phone's texts in `messages` from before the newest `page`, which it doesn't replace. None
/// when that page is empty: the phone has none of the conversation's any more.
pub(super) fn older_than_page(messages: &mut Vec<SmsMessage>, page: &[SmsMessage]) -> Vec<SmsMessage> {
    let oldest = page.last().map(|m| m.date);
    messages
        .drain(..)
        .filter(|m| oldest.is_some_and(|oldest| m.date < oldest) && !m.id.starts_with("local:"))
        .collect()
}

/// Whether conversation `thread` is still open, as at `generation`, with texts from the phone.
pub(super) fn shows_texts(s: &State, generation: u64, thread: &str) -> bool {
    s.generation == generation
        && s.thread.as_deref() == Some(thread)
        && s.messages.iter().any(|m| !m.id.starts_with("local:"))
}

/// Whether a loaded messages page still belongs to the open conversation, clearing
/// `loading_older` only when that conversation's matching older-page load finished.
pub(super) fn accept_messages_page(
    s: &mut State,
    generation: u64,
    thread: &str,
    older_token: Option<u64>,
) -> bool {
    if s.generation != generation || s.thread.as_deref() != Some(thread) {
        return false;
    }
    // Only the matching older-page load ends it: a refresh or a reply from an
    // earlier visit to the same thread must not clear or merge into this one.
    if let Some(token) = older_token {
        if s.older_load != token {
            return false;
        }
        s.loading_older = false;
    }
    true
}

/// Whether the phone failed at one request or was too late for it, which says nothing of
/// what's shown already: a phone that's gone is told by its link.
fn once_only(e: &Error) -> bool {
    Status::of(e) == Status::Failed || matches!(e, Error::Timeout)
}

/// The phone couldn't list its conversations. Those shown stay usable when it's only late.
pub(super) fn note_unlisted(s: &mut State, e: Error) {
    let usable = has_visible_chats(s) || (once_only(&e) && !s.threads.is_empty());
    s.status = if usable { Status::Ready } else { Status::of(&e) };
    s.threads_error = Some(e);
}

/// The phone couldn't read the open conversation, or (`older`) its older messages.
pub(super) fn note_unreadable(s: &mut State, e: &Error, older: bool) {
    // Not asked for again and again: the next reload finds the rest.
    if older {
        s.more = false;
    }
    s.read_failed = s.messages.iter().all(|m| m.id.starts_with("local:"));
    // One conversation that can't be read says nothing of the others listed.
    if !has_visible_chats(s) && (!once_only(e) || s.threads.is_empty()) {
        s.status = Status::of(e);
    }
}

pub(super) fn load_messages(before: Option<i64>) {
    let Some((device, thread, generation, older_load)) =
        state(|s| Some((s.device?, s.thread.clone()?, s.generation, s.older_load)))
    else {
        return;
    };
    if thread.starts_with("chat:") {
        load_chat_threads();
        return;
    }
    // Around a found message, what's newest isn't shown: it's read once the user goes there.
    if before.is_none() && state(|s| s.window && s.at.is_none()) {
        return;
    }
    load_messages_for(device, thread, generation, before.map(|b| (b, older_load)));
}

fn load_messages_for(device: DeviceId, thread: String, generation: u64, older: Option<(i64, u64)>) {
    let before = older.map(|(before, _)| before);
    let older_token = older.map(|(_, token)| token);
    let Some(node) = core_host::node() else {
        if let Some(token) = older_token
            && state(|s| accept_messages_page(s, generation, &thread, Some(token)))
        {
            changed();
        }
        return;
    };
    core_host::spawn(async move {
        let at = if older.is_none() { state(|s| s.at.clone()) } else { None };
        let result = match &at {
            Some(at) => read_around(&node, device, at).await,
            None => crate::calls::asked_twice(
                || node.sms_messages(device, thread.clone(), before, PAGE),
                || before.is_none() && state(|s| shows_texts(s, generation, &thread)),
            )
            .await
            .map(|page| (page, false)),
        };
        let found = at.is_some() && result.is_ok();
        let wanted = state(|s| {
            // Read for one way to open it, and asked for in another since.
            if older.is_none() && (s.at != at || (at.is_none() && s.window)) {
                return Vec::new();
            }
            if !accept_messages_page(s, generation, &thread, older_token) {
                return Vec::new();
            }
            if older.is_none() {
                s.at = None;
            }
            match result {
                Ok((page, window)) => {
                    s.read_failed = false;
                    if before.is_none() {
                        // The latest page replaces what was there, keeping
                        // older pages already read.
                        // Texts sent from here that the phone doesn't list
                        // yet stay, marked: a failed one is on no phone's
                        // list, and some phones store a sent one late or never.
                        let failed = unlisted_local(&s.messages, &page);
                        let older = older_than_page(&mut s.messages, &page);
                        s.messages = page;
                        s.messages.extend(older);
                        if !failed.is_empty() {
                            s.messages.extend(failed);
                            s.messages.sort_by_key(|m| std::cmp::Reverse(m.date));
                        }
                        // A short page isn't the last one: the phone cuts it when it's too
                        // large to send. The last is the one that brings nothing.
                        s.more = !s.at_start && !s.messages.is_empty();
                        s.window = window;
                        if let Some(at) = at.filter(|at| s.messages.iter().any(|m| m.id == at.message)) {
                            s.focus_message = Some(at.message);
                        }
                        if let Some(n) =
                            s.notification.as_ref().filter(|n| n.thread.as_deref() == Some(thread.as_str()))
                        {
                            s.focus_message = message_for_notification(&s.messages, &n.text, n.when);
                            if s.focus_message.is_some() {
                                s.notification = None;
                            }
                        }
                    } else {
                        // A phone may send again what's in the oldest
                        // message's second (MMS dates are whole seconds).
                        let known: std::collections::HashSet<String> =
                            s.messages.iter().map(|m| m.id.clone()).collect();
                        let had = s.messages.len();
                        s.messages.extend(page.into_iter().filter(|m| !known.contains(&m.id)));
                        s.at_start = s.messages.len() == had;
                        s.more = !s.at_start;
                    }
                    s.messages
                        .iter()
                        .flat_map(|m| m.parts.iter())
                        .filter(|p| {
                            (p.mime.starts_with("image/") || p.mime.starts_with("audio/"))
                                && !s.pictures.contains_key(&p.id)
                        })
                        .map(|p| (p.id.clone(), p.mime.starts_with("image/")))
                        .collect()
                }
                Err(e) => {
                    tracing::debug!(error = %e, "can't read a conversation");
                    note_unreadable(s, &e, before.is_some());
                    Vec::new()
                }
            }
        });
        changed();
        // The found one is among the newest.
        if found && state(|s| s.generation == generation && s.shows_newest()) {
            read_to_newest();
        }
        fetch_pictures(device, generation, wanted).await;
    });
}

/// Fetches message `parts` (an ID, and whether it's shown as a picture) to files.
async fn fetch_pictures(device: DeviceId, generation: u64, parts: Vec<(String, bool)>) {
    let Some(node) = core_host::node() else { return };
    let dir = files_dir();
    for (id, shown) in parts {
        let Ok((mime, data)) = node.sms_part(device, id.clone()).await else { continue };
        if shown && !crate::icons::is_picture(&data) {
            // Not one the app shows: noted, so it isn't fetched again.
            let current = state(|s| {
                let current = s.generation == generation;
                if current {
                    s.pictures.insert(id, PathBuf::new());
                }
                current
            });
            if !current {
                return;
            }
            changed();
            continue;
        }
        let ext = if mime.contains("png") {
            "png"
        } else if mime.contains("gif") {
            "gif"
        } else if mime.contains("webp") {
            "webp"
        } else if mime.contains("mp4") || mime.contains("m4a") || mime.contains("aac") {
            "m4a"
        } else if mime.contains("mpeg") || mime.contains("mp3") {
            "mp3"
        } else if mime.contains("ogg") {
            "ogg"
        } else if mime.contains("wav") {
            "wav"
        } else if mime.contains("amr") {
            "amr"
        } else if mime.contains("3gp") {
            "3gp"
        } else {
            "jpg"
        };
        let path = dir
            .join(format!("sms-part-{:016x}.{ext}", crate::photos::fingerprint(&format!("{device} {id}"))));
        if std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, &data)).is_err() {
            continue;
        }
        let current = state(|s| {
            let current = s.generation == generation;
            if current {
                s.pictures.insert(id, path);
            }
            current
        });
        if !current {
            return;
        }
        changed();
    }
}
