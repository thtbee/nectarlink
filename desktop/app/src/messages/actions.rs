// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- What the page asks ----

/// Sets the active app filter (`""` for all, `"sms"` for SMS only, or package name).
pub fn set_app_filter(app: String) {
    let app = app.trim().to_owned();
    let updated = state(|s| {
        if s.app_filter == app {
            false
        } else {
            s.app_filter = app;
            true
        }
    });
    if updated {
        changed();
    }
}

/// The date of `thread`'s latest message: as listed, or newer when the open
/// conversation has one the list doesn't yet.
fn thread_date(s: &State, thread: &str) -> Option<i64> {
    if thread.starts_with("chat:") {
        return s.chat_threads.iter().find(|t| t.thread_id == thread).map(|t| t.updated_ms);
    }
    let listed = s.conversation(thread).map(|t| t.date);
    let newest = (s.thread.as_deref() == Some(thread)).then(|| s.messages.first().map(|m| m.date)).flatten();
    listed.into_iter().chain(newest).max()
}

/// Leaves `ids`' conversation if it's open: deleted, marked unread or archived, it's done with.
fn close_if_open(ids: &[String]) {
    if state(|s| s.thread.as_ref().is_some_and(|t| ids.contains(t))) {
        close_thread();
    }
}

/// What the page (and the badges) show changed with what was done to conversations.
fn managed() {
    changed();
    crate::badges::publish();
}

/// Whether `device` is the phone shown. What the page asks is about the phone
/// it showed then: conversation IDs repeat from phone to phone, so a request
/// for another one is dropped.
fn is_shown(device: DeviceId) -> bool {
    let shown = state(|s| s.device == Some(device));
    if !shown {
        tracing::debug!("a request about conversations of a phone no longer shown");
    }
    shown
}

pub(super) fn filter_matches_sms(app_filter: &str) -> bool {
    let f = app_filter.trim();
    f.is_empty() || f == "sms"
}

pub(super) fn filter_matches_chat(app_filter: &str, app: &str) -> bool {
    let f = app_filter.trim();
    f.is_empty() || (f != "sms" && app == f)
}

/// The conversations a Mark as read pass is for.
#[derive(Debug, Clone, Copy)]
pub(super) enum ReadScope<'a> {
    /// Every conversation the list shows under this app filter: Mark all as read.
    Filter(&'a str),
    /// These conversations, chosen in the list.
    Ids(&'a BTreeSet<String>),
}

/// What a Mark as read pass did, for what has to follow outside the state lock.
#[derive(Debug, Default)]
pub(super) struct MarkedAllRead {
    /// Whether `seen` moved on, so it's saved.
    pub(super) seen_changed: bool,
    /// Conversations whose "marked unread" here ends.
    pub(super) clear_local: Vec<String>,
    /// Texts the phone calls unread, each as of its latest message.
    pub(super) sms_for_phone: Vec<(String, i64)>,
    /// Chat-app conversations to mark read in the store.
    pub(super) chats_read: Vec<String>,
}

/// Applies a mark-read pass to `s` for the conversations of `scope`: updates `s.seen` for
/// SMS and zeroes unread counts on the visible chat threads among them.
pub(super) fn mark_read_in_state(
    s: &mut State,
    hidden: &BTreeSet<String>,
    scope: ReadScope<'_>,
) -> MarkedAllRead {
    let mut done = MarkedAllRead::default();
    let scope = match scope {
        ReadScope::Filter(app_filter) => ReadScope::Filter(shown_filter(app_filter.trim(), hidden)),
        ids => ids,
    };
    let sms_in = |id: &str| match scope {
        ReadScope::Filter(app_filter) => filter_matches_sms(app_filter),
        ReadScope::Ids(ids) => ids.contains(id),
    };
    let chat_in = |ct: &ChatThreadRecord| match scope {
        ReadScope::Filter(app_filter) => filter_matches_chat(app_filter, &ct.app),
        ReadScope::Ids(ids) => ids.contains(&ct.thread_id),
    };

    for t in s.threads.iter().filter(|t| sms_in(&t.id)) {
        done.clear_local.push(t.id.clone());
        if s.seen.get(&t.id).is_none_or(|seen| *seen < t.date) {
            s.seen.insert(t.id.clone(), t.date);
            done.seen_changed = true;
        }
        // Only what the phone calls unread is worth asking it about.
        if t.unread > 0 {
            done.sms_for_phone.push((t.id.clone(), t.date));
        }
    }

    for ct in &mut s.chat_threads {
        if !hidden.contains(&ct.app) && chat_app_visible(&ct.app) && chat_in(ct) {
            done.clear_local.push(ct.thread_id.clone());
            if ct.unread > 0 {
                done.chats_read.push(ct.thread_id.clone());
                ct.unread = 0;
            }
        }
    }

    done
}

/// Marks conversations shown on `device` (scoped to `app_filter`: `""` for all,
/// `"sms"` for SMS, or a package name) read here, updates badges, and forwards
/// chat-app read resets (plus SMS read asks when `mark_read_on_phone` is on).
pub fn mark_all_read(device: DeviceId, app_filter: &str) {
    mark_read(device, ReadScope::Filter(app_filter));
}

/// Marks `device`'s conversations `ids` read here as Mark all as read does: saves what was
/// read, ends a "marked unread", clears the badges, and asks the phone about the texts it
/// calls unread when "Sync read state with the phone" is on.
pub fn mark_threads_read(device: DeviceId, ids: Vec<String>) {
    if ids.is_empty() {
        return;
    }
    mark_read(device, ReadScope::Ids(&ids.into_iter().collect()));
}

fn mark_read(device: DeviceId, scope: ReadScope<'_>) {
    if !is_shown(device) {
        return;
    }
    let hidden = core_host::try_host().map(|host| host.hub.read(AppState::hidden_apps)).unwrap_or_default();
    let (done, seen) = state(|s| {
        let done = mark_read_in_state(s, &hidden, scope);
        let seen = done.seen_changed.then(|| s.seen.clone());
        (done, seen)
    });
    if let Some(seen) = seen {
        nectarlink_core::threads::spawn("messages-save-seen", move || save_seen(device, &seen));
    }
    if !done.clear_local.is_empty() {
        messages_local::update(device, |l| {
            for id in &done.clear_local {
                l.clear_unread(id);
            }
        });
    }
    if let Some(node) = core_host::node() {
        for thread_id in &done.chats_read {
            node.mark_chat_thread_read(device, thread_id);
        }
    }
    if MARK_READ_ON_PHONE.load(Ordering::Relaxed) {
        ask_phone_mark_read(device, done.sms_for_phone);
    }
    managed();
}

/// Marks `device`'s conversations unread, until they're opened, and on the phone too when it
/// offers it and "Sync read state with the phone" is on: with it off, the phone is left alone.
pub fn mark_threads_unread(device: DeviceId, ids: Vec<String>) {
    if !is_shown(device) {
        return;
    }
    messages_local::update(device, |l| {
        for id in &ids {
            l.mark_unread(id);
        }
    });
    close_if_open(&ids);
    managed();
    mark_unread_on_phone(device, ids.into_iter().map(|thread| (thread, None)).collect());
}

/// Marks messages of `thread`, open on `device`, unread (what's chosen of them that was
/// received), and leaves it: on the phone each of them, so its count follows; here the
/// conversation is marked unread until it's opened.
pub fn mark_messages_unread(device: DeviceId, thread: String, ids: Vec<String>) {
    let Some(received) = state(|s| {
        if s.device != Some(device) || s.thread.as_ref() != Some(&thread) {
            return None;
        }
        Some(
            s.messages
                .iter()
                .filter(|m| !m.outgoing && ids.contains(&m.id))
                .map(|m| m.id.clone())
                .collect::<Vec<String>>(),
        )
    }) else {
        return;
    };
    messages_local::update(device, |l| l.mark_unread(&thread));
    close_if_open(std::slice::from_ref(&thread));
    managed();
    mark_unread_on_phone(device, received.into_iter().map(|id| (thread.clone(), Some(id))).collect());
}

/// Asks the phone to mark unread what `targets` name: a text conversation's latest received
/// text (no message) or one message of it. Not the chats read from notifications, which the
/// phone has no messages for. Done only when the phone offers it and the user turned on syncing
/// the read state; they stay marked unread here either way, and a phone that can't is only logged.
fn mark_unread_on_phone(device: DeviceId, targets: Vec<(String, Option<String>)>) {
    if !MARK_READ_ON_PHONE.load(Ordering::Relaxed) {
        return;
    }
    let Some(node) = core_host::node().filter(|n| n.peer_offers(device, nectarlink_core::SMS_MARK_UNREAD))
    else {
        tracing::info!(device = %device.short(), "the phone can't mark texts unread: only marked here");
        return;
    };
    let targets: Vec<(String, Option<String>)> =
        targets.into_iter().filter(|(t, _)| !t.starts_with("chat:")).collect();
    if targets.is_empty() {
        return;
    }
    // Opened again later, they're worth marking read on the phone again.
    MARKED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_default()
        .retain(|(d, t, _)| *d != device || !targets.iter().any(|(thread, _)| thread == t));
    core_host::spawn(async move {
        let mut marked = false;
        for (thread, message) in targets {
            match node.sms_mark_unread(device, thread, message).await {
                Ok(()) => marked = true,
                Err(e) => {
                    tracing::info!(device = %device.short(), error = %e, "the phone didn't mark a text unread");
                }
            }
        }
        // The phone's own counts, rather than a guess: a message chosen may have been unread already.
        if marked && state(|s| s.device == Some(device)) {
            tracing::info!(device = %device.short(), "the phone marked texts unread");
            load_threads();
        }
    });
}

/// Archives `device`'s conversations on this PC: listed apart, under Archived, they still count
/// towards the badges and still notify. The phone keeps them as they are.
pub fn archive_threads(device: DeviceId, ids: Vec<String>) {
    if !is_shown(device) {
        return;
    }
    messages_local::update(device, |l| {
        for id in &ids {
            l.archive_thread(id);
        }
    });
    close_if_open(&ids);
    managed();
}

/// Brings `device`'s archived conversations back to the main list.
pub fn unarchive_threads(device: DeviceId, ids: Vec<String>) {
    if !is_shown(device) {
        return;
    }
    messages_local::update(device, |l| {
        for id in &ids {
            l.unarchive_thread(id);
        }
    });
    managed();
}

/// Deletes `device`'s conversations from this PC. A text conversation stays on
/// the phone and shows again, with only the newer texts, when one arrives, unless `on_phone`
/// (the user chose it, each time) also has the phone delete it; a chat read from
/// notifications is removed from the PC's own store.
pub fn delete_threads(device: DeviceId, ids: Vec<String>, on_phone: bool) {
    if !is_shown(device) {
        return;
    }
    // Never up to a date still to come (a clock that ran ahead): it would hide what they write
    // until then.
    let now = now_ms();
    let dates: Vec<(String, i64)> =
        state(|s| ids.iter().filter_map(|id| Some((id.clone(), thread_date(s, id)?.min(now)))).collect());
    if let Some(node) = core_host::node() {
        for (id, _) in dates.iter().filter(|(id, _)| id.starts_with("chat:")) {
            node.delete_chat_thread(device, id);
        }
        // Not listed because these had its texts: with them gone it would be.
        for chat in chats_of(&node, device, &ids) {
            node.delete_chat_thread(device, &chat);
        }
    }
    messages_local::update(device, |l| {
        for (id, date) in &dates {
            l.delete_thread(id, *date);
        }
    });
    close_if_open(&ids);
    state(|s| {
        s.chat_threads.retain(|t| !ids.contains(&t.thread_id));
        s.recent.retain(|(t, _)| !ids.contains(t));
    });
    managed();
    if on_phone {
        // Up to the newest text shown here: one that came since is nobody's to delete unseen.
        delete_on_phone(
            device,
            dates
                .into_iter()
                .filter(|(t, _)| !t.starts_with("chat:"))
                .map(|(thread, shown)| PhoneDelete::Conversation { thread, shown })
                .collect(),
        );
    }
}

/// Why the phone didn't delete, in words for the user. What was deleted here stays deleted.
pub fn delete_problem(error: &Error) -> String {
    match error {
        Error::Offline | Error::NotPaired | Error::Timeout | Error::Network(_) => {
            tr!("Messages", "Deleted on this PC only. The phone isn't connected.")
        }
        Error::Denied => {
            tr!("Messages", "Deleted on this PC only. Messages are off for this PC on the phone.")
        }
        Error::Unsupported => tr!("Messages", "Deleted on this PC only. The phone doesn't allow it."),
        _ => tr!("Messages", "Deleted on this PC only. The phone refused."),
    }
}

/// What the phone is asked to delete.
enum PhoneDelete {
    /// A conversation, its texts up to the date (ms) of the newest the PC showed.
    Conversation { thread: String, shown: i64 },
    /// Only these messages of a conversation.
    Messages { thread: String, ids: Vec<String> },
}

/// Asks the phone to delete conversations or only some of their messages, the user having
/// chosen to. Not undoable, and never on its own: a list of messages that is empty deletes
/// nothing, not the conversation. A phone that couldn't says so, in words; the PC's side was
/// already done.
fn delete_on_phone(device: DeviceId, requests: Vec<PhoneDelete>) {
    let requests: Vec<_> = requests
        .into_iter()
        .filter(|request| !matches!(request, PhoneDelete::Messages { ids, .. } if ids.is_empty()))
        .collect();
    if requests.is_empty() {
        return;
    }
    let Some(node) = core_host::node() else {
        crate::bridge::app::show_message(delete_problem(&Error::Offline));
        return;
    };
    core_host::spawn(async move {
        let mut failed = None;
        for request in requests {
            let (thread, batches, before) = match request {
                PhoneDelete::Conversation { thread, shown } => (thread, vec![Vec::new()], Some(shown.max(1))),
                PhoneDelete::Messages { thread, ids } => (
                    thread,
                    ids.chunks(nectarlink_core::SMS_MAX_DELETE).map(<[String]>::to_vec).collect(),
                    None,
                ),
            };
            for batch in batches {
                if let Err(e) = node.sms_delete(device, thread.clone(), batch, before).await {
                    tracing::info!(device = %device.short(), error = %e, "the phone didn't delete");
                    failed.get_or_insert(e);
                }
            }
        }
        match failed {
            Some(e) => crate::bridge::app::show_message(delete_problem(&e)),
            // The phone's list lost them.
            None => {
                if state(|s| s.device == Some(device)) {
                    refresh_threads();
                }
            }
        }
    });
}

/// Deletes messages of `thread`, open on `device`, from this PC, by the IDs the
/// page shows. Texts stay on the phone and stay hidden here, by ID and date, unless
/// `on_phone` (the user chose it, each time) also has the phone delete them; chat messages
/// are hidden in the PC's own store, which keeps them from coming back with the next
/// notification.
pub fn delete_messages(device: DeviceId, thread: String, ids: Vec<String>, on_phone: bool) {
    let Some((newest, texts, rows, date)) = state(|s| {
        if s.device != Some(device) || s.thread.as_ref() != Some(&thread) {
            return None;
        }
        let date = thread_date(s, &thread)?;
        if thread.starts_with("chat:") {
            let rows: Vec<i64> =
                s.chat_messages.iter().filter(|m| ids.contains(&m.id.to_string())).map(|m| m.id).collect();
            let local = messages_local::read(device);
            let newest = shown_chat_messages(&s.chat_messages, &local, &thread)
                .last()
                .is_some_and(|m| rows.contains(&m.id));
            Some((newest, Vec::new(), rows, date))
        } else {
            let local = messages_local::read(device);
            let newest = s
                .messages
                .iter()
                .find(|m| !local.message_hidden(&thread, &m.id, m.date))
                .is_some_and(|m| ids.contains(&m.id));
            let texts: Vec<(String, i64)> =
                s.messages.iter().filter(|m| ids.contains(&m.id)).map(|m| (m.id.clone(), m.date)).collect();
            // Around a found message, the newest of these isn't the conversation's.
            Some((newest && !s.window, texts, Vec::new(), date))
        }
    }) else {
        tracing::debug!("messages to delete aren't in the conversation open");
        return;
    };
    messages_local::update(device, |l| {
        l.delete_messages(
            &thread,
            texts.iter().map(|(id, date)| (id.as_str(), *date)),
            newest.then_some(date),
        );
    });
    if !rows.is_empty() {
        if let Some(node) = core_host::node() {
            for id in rows.iter().filter(|id| **id > 0) {
                node.delete_chat_message(device, &thread, *id);
            }
        }
        state(|s| {
            s.chat_messages.retain(|m| !rows.contains(&m.id));
            s.failed_replies.retain(|m| !rows.contains(&m.id));
        });
    }
    managed();
    if on_phone && !thread.starts_with("chat:") {
        // Only what the phone listed: a text still being sent has no number there yet.
        let phone_ids: Vec<String> = texts
            .into_iter()
            .map(|(id, _)| id)
            .filter(|id| id.starts_with("sms:") || id.starts_with("mms:"))
            .collect();
        delete_on_phone(device, vec![PhoneDelete::Messages { thread, ids: phone_ids }]);
    }
}

impl State {
    pub(super) fn select_phone(&mut self, device: DeviceId) {
        if self.device != Some(device) {
            *self = State { device: Some(device), seen: load_seen(device), ..self.emptied() };
        }
    }
}

/// Why a text wasn't sent, for the page; `group` when it was to several people.
fn send_problem(error: &Error, group: bool) -> String {
    match error {
        // Only a phone with `sms.group` is asked for a group text (#720).
        Error::Unsupported if group => tr!("Messages", "To text a group, update NectarLink on the phone."),
        Error::Denied => tr!("Messages", "Messages are turned off for this phone."),
        Error::Unsupported => tr!("Messages", "Allow texts for this PC in NectarLink on the phone."),
        Error::Timeout => no_answer(),
        Error::Offline | Error::NotPaired => tr!("Messages", "The phone isn't connected."),
        Error::TooLarge => {
            tr!("Messages", "Too large to send. The limit is 900 KB.")
        }
        _ => tr!("Messages", "The phone couldn't send it."),
    }
}

/// The phone got a text, and the link went or it took too long: it may have sent it.
pub(crate) fn no_answer() -> String {
    tr!("Messages", "The phone didn't answer. Check there if your text went out before you send it again.")
}

/// Why a reply to a chat wasn't sent.
pub(crate) fn chat_reply_problem(error: &Error) -> String {
    match error {
        Error::Denied => tr!("Messages", "Notifications are turned off for this phone."),
        Error::Timeout => no_answer(),
        Error::Offline | Error::NotPaired => tr!("Messages", "The phone isn't connected."),
        _ => tr!(
            "Messages",
            "Couldn't send that reply. The notification is gone from your phone, or shows another chat now."
        ),
    }
}

/// Sends a text or inline chat reply in `thread` of `device`, the conversation the page shows.
/// False when it isn't on its way, so the text stays in the box: another conversation may have
/// opened (a clicked notification's, say) that the page doesn't show yet.
pub fn send(device: DeviceId, thread: String, body: String) -> bool {
    if thread.starts_with("chat:") {
        return send_chat_reply(device, thread, body);
    }
    let to = state(|s| s.addresses_of_open(device, &thread));
    let can_group = core_host::node().is_some_and(|node| node.peer_sends_group_sms(device));
    match to {
        Some(to) if to.len() == 1 || can_group => send_text(device, Some(thread), to, String::new(), body),
        Some(_) => {
            crate::bridge::app::show_message(tr!(
                "Messages",
                "To reply to a group, update NectarLink on the phone."
            ));
            false
        }
        None => not_loaded(),
    }
}

/// What the page shows isn't what's open here (any more): nothing is sent.
fn not_loaded() -> bool {
    crate::bridge::app::show_message(tr!(
        "Messages",
        "Not sent. The conversation is still loading. Try again in a moment."
    ));
    false
}

fn send_chat_reply(device: DeviceId, thread_id: String, body: String) -> bool {
    let text = body.trim().to_owned();
    if text.is_empty() {
        return false;
    }
    let Some(node) = core_host::node() else { return not_ready() };
    let now = now_ms();
    let local_id = -now.max(1);
    let reply = ChatMessageRecord {
        id: local_id,
        peer: device,
        thread_id: thread_id.clone(),
        sender: None,
        text: text.clone(),
        time_ms: now,
        self_sent: true,
        avatar: None,
    };
    let open = state(|s| {
        let open = s.shows(device, Some(&thread_id));
        if open {
            s.sending = true;
            s.chat_messages.push(reply.clone());
        }
        open
    });
    if !open {
        return not_loaded();
    }
    changed();
    core_host::spawn(async move {
        let result = node.reply_chat_thread(device, &thread_id, text.clone()).await;
        let refreshed_threads = chat_threads_of(&node, device);
        let refreshed_messages = node.chat_messages(device, &thread_id, PAGE);
        state(|s| {
            s.sending = false;
            // Only for the phone still shown; and a reply that failed stays,
            // marked "Not sent", rather than vanish or say "Sending…" forever.
            // Also while another phone is shown: its chat has it once it's open again.
            if result.is_err() {
                // The chat's own messages say, once they come.
                if matches!(result, Err(Error::Timeout)) {
                    s.unsure_replies.insert(local_id);
                }
                s.failed_replies.push(reply.clone());
            }
            if s.device == Some(device) {
                s.chat_threads = refreshed_threads;
                if result.is_err() {
                    let open = s.thread.as_deref() == Some(&thread_id);
                    if open && !s.chat_messages.iter().any(|m| m.id == local_id) {
                        s.chat_messages.push(reply);
                    }
                }
                if result.is_ok() && s.thread.as_deref() == Some(&thread_id) {
                    set_chat_messages(s, &thread_id, refreshed_messages);
                }
            }
        });
        changed();
        if let Err(e) = result {
            let unsure = matches!(e, Error::Timeout);
            crate::unsent_replies::tell_if_unseen(chat_reply_problem(&e), unsure, text);
        }
    });
    true
}

/// The app is still starting: nothing can be sent, and nothing is waiting to be.
fn not_ready() -> bool {
    crate::bridge::app::show_message(crate::bridge::app::describe(&nectarlink_core::Error::Offline));
    false
}

/// Sends the page's new message (and optional staged MMS image attachment) from `device` to a
/// number, `name`d if it's a contact's, then has its conversation opened. To several numbers,
/// one group text (#720). False when it isn't on its way, as [`send`].
pub fn send_to(device: DeviceId, to: Vec<String>, name: String, body: String) -> bool {
    send_text(device, None, to, name, body)
}

/// Sends a text in `thread`, the conversation open on `device`, or a new one (`None`).
fn send_text(device: DeviceId, thread: Option<String>, to: Vec<String>, name: String, body: String) -> bool {
    static NEXT_LOCAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let Some(node) = core_host::node() else { return not_ready() };
    let now = now_ms();
    let seq = NEXT_LOCAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let local_id = format!("local:{now}:{seq}");
    if state(|s| !s.shows(device, thread.as_deref())) {
        return not_loaded();
    }
    if state(State::lost_kept_sim) {
        crate::bridge::app::show_message(tr!(
            "Messages",
            "Not sent. The SIM this was for isn't in the phone any more. Send again to use another."
        ));
        return false;
    }
    let mut left_window = false;
    let Some((attachments, mut unsent, sim, started)) = state(|s| {
        // Again, under the lock that sends it.
        if !s.shows(device, thread.as_deref()) {
            return None;
        }
        if s.staged_attachment.as_ref().is_some_and(|a| a.pending.is_some()) {
            return None;
        }
        let valid_att =
            s.staged_attachment.as_ref().filter(|a| a.error.is_empty() && !a.data.is_empty()).cloned();
        if body.trim().is_empty() && valid_att.is_none() {
            return None;
        }
        // If it fails, the recipient, text and picture are kept together, and come back to the
        // box when it's free: a new conversation has no message to mark "Not sent", and one
        // left for another phone or a closed window no longer does.
        if s.thread.is_none() {
            // Who it's to now counts, not who the message was started with.
            s.moved();
        }
        // It shows after the newest.
        left_window = s.leave_window();
        let name = match s.thread.as_deref().and_then(|id| s.conversation(id)) {
            Some(t) if t.names.len() == 1 => t.names[0].clone(),
            _ => name.clone(),
        };
        let unsent = Kept {
            id: 0,
            device,
            to: to.join(", "),
            name,
            body: body.clone(),
            attachment: s.staged_attachment.clone(),
            sim: s.sim(),
            kind: KeptKind::Failed,
        };
        let sim = unsent.sim.clone();
        if s.thread.is_none() {
            s.end_kept_sim();
        }
        s.staged_attachment = None;
        s.sending = true;
        s.compose_to = None;
        s.compose_name = None;
        let mut parts = Vec::new();
        let mut attachments = Vec::new();
        if let Some(att) = valid_att {
            let part_id = format!("local-part:{now}:{seq}");
            // An image without a preview isn't a picture the app shows.
            let unshown = || att.mime.starts_with("image/").then(PathBuf::new);
            if let Some(path) = att.preview_path.or_else(unshown) {
                s.pictures.insert(part_id.clone(), path);
            }
            parts.push(SmsPart { id: part_id, mime: att.mime.clone(), size: att.data.len() as u64 });
            attachments.push(SmsAttachment { mime: att.mime, data: att.data });
        }
        // Shown at once as "Sending…"; the phone's copy replaces it.
        if let Some(thread) = s.thread.clone() {
            s.messages.insert(
                0,
                SmsMessage {
                    id: local_id.clone(),
                    thread,
                    address: to.join(", "),
                    body: body.clone(),
                    date: now,
                    outgoing: true,
                    status: Some("pending".into()),
                    parts,
                    sim: sim.clone(),
                },
            );
        }
        Some((attachments, unsent, sim, (s.generation, s.visit)))
    }) else {
        return false;
    };
    changed();
    if left_window {
        load_messages(None);
        read_to_newest();
    }
    let is_new = thread.is_none();
    core_host::spawn(async move {
        let group = to.len() > 1;
        let on_sim = sim.is_some();
        let text = body.clone();
        let result = if group {
            node.send_group_sms(device, to.clone(), body, attachments, sim).await
        } else {
            node.send_sms_on(device, to.clone(), body, attachments, sim).await
        };
        if result.is_ok() {
            drop_sent_again(&unsent);
        }
        // The phone may have sent it: its own list says, once it can be read.
        let unsure = matches!(result, Err(Error::Timeout));
        if unsure {
            unsent.kind = KeptKind::Unsure { sent: now };
        }
        let unshown = state(|s| {
            s.sending = false;
            let shown = s.set_status(
                &local_id,
                match &result {
                    Ok(()) => "sent",
                    Err(_) if unsure => "unsure",
                    Err(_) => "failed",
                },
            );
            if result.is_ok() {
                return None;
            }
            if on_sim {
                // It may be the SIM that's gone: the next text needs one that's there.
                s.sims_loaded = false;
            }
            if shown {
                s.unsent.push((local_id, unsent));
                return None;
            }
            // Gone from a conversation still here, it's the phone's own copy that shows, or it
            // was deleted.
            (is_new || s.generation != started.0).then_some(unsent)
        });
        if let Some(unsent) = unshown {
            // Never into the box from here: it may have someone else's text by now. The page
            // takes it when nothing is being written, and lists it as not sent until then.
            keep(unsent);
        }
        changed();
        match result {
            Ok(()) => {
                // The phone also says so when it has stored it; this is sooner.
                tokio::time::sleep(std::time::Duration::from_millis(600)).await;
                if is_new {
                    state(|s| s.await_sent(started.0, started.1, &to));
                }
                reload();
            }
            Err(e) => {
                crate::unsent_replies::tell_if_unseen(send_problem(&e, group), unsure, text);
                // Still connected: its list says now. Else it's read when it's back.
                if (unsure || on_sim) && node.session_epoch(&device).is_some() {
                    reload();
                }
            }
        }
    });
    true
}

impl State {
    /// Whether `device`'s conversation `thread` is the open one, or none is for `None`: what
    /// the page showed when the user pressed Send.
    pub(super) fn shows(&self, device: DeviceId, thread: Option<&str>) -> bool {
        self.device == Some(device) && self.thread.as_deref() == thread
    }

    /// Who `thread` is with, while it's the one open on `device`.
    pub(super) fn addresses_of_open(&self, device: DeviceId, thread: &str) -> Option<Vec<String>> {
        if !self.shows(device, Some(thread)) {
            return None;
        }
        self.conversation(thread).map(|t| t.addresses.clone())
    }

    /// Notes what became of a text sent from here, also when its conversation was left since.
    /// False when it isn't in any conversation here.
    pub(super) fn set_status(&mut self, local_id: &str, status: &str) -> bool {
        let left = self.recent.iter_mut().flat_map(|(_, messages)| messages.iter_mut());
        let found = self.messages.iter_mut().chain(left).find(|m| m.id == local_id);
        found.map(|m| m.status = Some(status.into())).is_some()
    }
}

/// How far apart a text sent from here and the phone's stored copy may be dated.
pub(super) const SENT_MATCH_MS: i64 = 10 * 60 * 1000;

/// The texts sent from here (`local:` ones) that `page`, the phone's latest
/// list, doesn't have: failed ones always, and the others (sent, pending, or
/// not known) until an outgoing text with the same body shows up near the same time.
pub(super) fn unlisted_local(messages: &[SmsMessage], page: &[SmsMessage]) -> Vec<SmsMessage> {
    messages
        .iter()
        .filter(|m| m.id.starts_with("local:"))
        .filter(|m| {
            m.status.as_deref() == Some("failed") || !page.iter().any(|p| is_copy(p, &m.body, m.date))
        })
        .cloned()
        .collect()
}

/// Whether `listed` is the phone's copy of the text `body` sent from here at `date`.
pub(super) fn is_copy(listed: &SmsMessage, body: &str, date: i64) -> bool {
    listed.outgoing && listed.body.trim() == body.trim() && (listed.date - date).abs() <= SENT_MATCH_MS
}

// ---- Texts that wait here ----

/// A text with no conversation open for it: it didn't go out, or was left unfinished.
/// Always with who it's for, so it never ends up in front of someone else.
#[derive(Debug, Clone)]
pub(super) struct Kept {
    /// Given by [`keep`].
    pub(super) id: i32,
    pub(super) device: DeviceId,
    /// Who it's to, as [`send_to`] takes them, joined with commas.
    pub(super) to: String,
    pub(super) name: String,
    pub(super) body: String,
    pub(super) attachment: Option<StagedAttachment>,
    /// The SIM it was to go out on, or `None` with only one: taken back, it's picked again.
    pub(super) sim: Option<String>,
    pub(super) kind: KeptKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KeptKind {
    /// Not sent by the user yet.
    Draft,
    /// Sent, and it didn't go out.
    Failed,
    /// Sent (ms) to a phone that never answered: it may have gone out.
    Unsure { sent: i64 },
}

/// Kept while the app runs, as drafts are. Locked on its own, never while [`state`] is asked for.
static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

pub(super) fn kept<T>(f: impl FnOnce(&mut Vec<Kept>) -> T) -> T {
    f(&mut KEPT.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Numbered as it's kept, so the page sees one that failed now as newer than a draft set
/// aside while it was on its way.
pub(super) fn keep(text: Kept) {
    kept(|all| all.push(Kept { id: next_id(), ..text }));
}

impl Kept {
    /// Whether this is what was `sent` now: the same words and picture to the same people.
    fn is_same_as(&self, sent: &Kept) -> bool {
        let to = |k: &Kept| k.to.split(", ").map(String::from).collect::<Vec<_>>();
        let picture = |k: &Kept| k.attachment.as_ref().map(|a| a.data.clone()).unwrap_or_default();
        self.device == sent.device
            && self.body.trim() == sent.body.trim()
            && same_people(&to(self), &to(sent))
            && picture(self) == picture(sent)
    }
}

/// `sent` went out: what failed before with the same words to the same people is dealt with,
/// and isn't offered again. Its bubble stays, and so does a draft.
pub(super) fn drop_sent_again(sent: &Kept) {
    state(|s| s.unsent.retain(|(_, failed)| !failed.is_same_as(sent)));
    kept(|all| all.retain(|k| k.kind == KeptKind::Draft || !k.is_same_as(sent)));
}

/// The texts not sent to the phone `old` yet are for `new`, the same one paired again.
pub fn move_kept(old: DeviceId, new: DeviceId) -> bool {
    kept(|all| {
        let mut moved = false;
        for text in all.iter_mut().filter(|text| text.device == old) {
            text.device = new;
            moved = true;
        }
        moved
    })
}

pub(super) fn forget_kept(device: DeviceId) {
    kept(|all| all.retain(|k| k.device != device));
}

/// The texts kept for `device`, newest first, for the page.
pub(super) fn kept_json(device: Option<DeviceId>) -> Value {
    kept(|all| {
        all.iter()
            .rev()
            .filter(|k| Some(k.device) == device)
            .map(|k| {
                json!({
                    "id": k.id,
                    "to": k.to,
                    "name": k.name,
                    "body": k.body,
                    "attachment": k.attachment.is_some(),
                    "state": match k.kind {
                        KeptKind::Draft => "draft",
                        KeptKind::Failed => "failed",
                        KeptKind::Unsure { .. } => "unsure",
                    },
                })
            })
            .collect()
    })
}

/// Drops the kept texts to `device` that may have gone out and are in its conversations: they did.
pub(super) async fn drop_sent(node: &nectarlink_core::Node, device: DeviceId) {
    let unsure: Vec<(i32, Vec<String>, String, i64)> = kept(|all| {
        all.iter()
            .filter(|k| k.device == device)
            .filter_map(|k| {
                let KeptKind::Unsure { sent } = k.kind else { return None };
                Some((k.id, k.to.split(", ").map(Into::into).collect(), k.body.clone(), sent))
            })
            .collect()
    });
    for (id, to, body, sent) in unsure {
        let thread = state(|s| {
            (s.device == Some(device)).then(|| conversation_with(s.known_threads(), &to)).flatten()
        });
        let Some(thread) = thread else { continue };
        let Ok(page) = node.sms_messages(device, thread, None, PAGE).await else { continue };
        if page.iter().any(|m| is_copy(m, &body, sent)) {
            drop_kept(id);
        }
    }
}

/// Sets a new message aside, unsent, as a draft to who it's for: the box is needed for
/// someone else. The picture staged for it goes along.
pub fn keep_draft(device: DeviceId, to: String, name: String, body: String) {
    let (attachment, sim) = state(|s| {
        if !s.shows(device, None) {
            return (None, None);
        }
        // Its own also when that's gone: the user hears of it before it's sent.
        let sim = s.kept_sim().cloned().or_else(|| s.sim());
        s.end_kept_sim();
        (s.staged_attachment.take().filter(|a| a.pending.is_none() && a.error.is_empty()), sim)
    });
    if body.trim().is_empty() && attachment.is_none() {
        return;
    }
    keep(Kept { id: 0, device, to, name, body, attachment, sim, kind: KeptKind::Draft });
    changed();
}

/// Hands a kept text back to the page's new message, its picture with it: who it's to, their
/// name and the text. `None`, and it stays, while a conversation is open on `device`.
pub fn take_kept(device: DeviceId, id: i32) -> Option<(String, String, String)> {
    if !state(|s| s.shows(device, None)) {
        return None;
    }
    let text = kept(|all| {
        let at = all.iter().position(|k| k.id == id && k.device == device)?;
        Some(all.remove(at))
    })?;
    state(|s| {
        if s.shows(device, None) {
            s.moved();
            s.staged_attachment = text.attachment;
            s.resume_sim(text.sim);
        }
    });
    changed();
    Some((text.to, text.name, text.body))
}

/// The user doesn't want a kept text any more.
pub fn drop_kept(id: i32) {
    kept(|all| all.retain(|k| k.id != id));
    changed();
}
