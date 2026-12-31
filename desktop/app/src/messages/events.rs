// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Package names of the phone's SMS apps: their notifications open the
/// conversation here when clicked.
pub(super) const SMS_APPS: &[&str] = &[
    "com.google.android.apps.messaging",
    // An iPhone's.
    "com.apple.MobileSMS",
    "com.samsung.android.messaging",
    "com.android.messaging",
    "com.android.mms",
    "com.oneplus.mms",
    "com.huawei.message",
    "com.sonyericsson.conversations",
];

/// What a text's notification says, to find its conversation and message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextNotification {
    /// Its key on the phone.
    pub key: String,
    pub app: String,
    pub title: String,
    pub text: String,
    /// Unix milliseconds.
    pub when: i64,
    /// The conversation it showed, when it came as a chat (RCS).
    pub conversation: Option<nectarlink_core::NotificationConversation>,
}

/// A text notification being opened, until its message is in view.
#[derive(Debug, Clone)]
pub(super) struct OpenFor {
    pub(super) title: String,
    pub(super) text: String,
    pub(super) when: i64,
    /// Its conversation, once listed.
    pub(super) thread: Option<String>,
}

/// Whether a notification from `app` is a text Messages can show for `device`.
pub fn shows_notification(device: DeviceId, app: &str) -> bool {
    SMS_APPS.contains(&app) && messages_available(device)
}

/// Opens the conversation a text's notification is from, with its message in
/// view. False when the notification isn't from an SMS app, or when Messages
/// can't show this phone's texts (permission off, or SMS not shared).
pub fn open_from_notification(device: DeviceId, n: TextNotification) -> bool {
    if !shows_notification(device, &n.app) {
        return false;
    }
    match n.conversation.as_ref().filter(|c| !c.title.trim().is_empty()) {
        // Texts that came as a chat (RCS) have one from their first notification. When it isn't
        // sure which, only the list shows: a click never opens somebody else's.
        Some(conversation) => {
            let node = core_host::node();
            let thread =
                node.as_ref().and_then(|node| node.chat_thread_of(device, &n.app, &n.key, conversation));
            // A chat that is texts isn't in the list: the texts are.
            let texts = node.zip(thread.as_ref()).and_then(|(node, chat)| texts_of(&node, device, chat));
            if texts.is_some() {
                let thread = texts.clone();
                state(|s| {
                    s.select_phone(device);
                    s.moved();
                    s.notification = Some(OpenFor { title: n.title, text: n.text, when: n.when, thread });
                });
            }
            let thread = texts.or(thread);
            open_device(device);
            match thread {
                Some(thread) => open_thread(thread),
                None => tracing::info!("a notification's chat isn't kept here"),
            }
        }
        None => {
            let known = state(|s| {
                s.select_phone(device);
                s.moved();
                let known = sure_thread_for_notification(&s.threads, &n.title, &n.text);
                s.notification =
                    Some(OpenFor { title: n.title, text: n.text, when: n.when, thread: known.clone() });
                known
            });
            // Asked for after that's noted, so the list finds it: without a sure one, the
            // conversation is offered once the list says which it is.
            open_device(device);
            if let Some(thread) = known {
                open_thread(thread);
            }
        }
    }
    crate::bridge::app::show_messages(device);
    true
}

/// Whether Messages can show this phone's texts.
fn messages_available(device: DeviceId) -> bool {
    core_host::host().hub.read(|s| sms_available(s, device))
}

pub(super) fn sms_available(s: &AppState, device: DeviceId) -> bool {
    use nectarlink_core::FeatureState;
    // An iPhone's, over Bluetooth, have their limits.
    matches!(
        s.matrices.get(&device).and_then(|m| m.state("messages.sms")),
        Some(FeatureState::Available | FeatureState::Partial { .. })
    )
}

/// The conversation a notification is from: the one with this title (a
/// contact's name, or the number the text came from), the one whose latest
/// text is the notification's when several are, then the most recent.
pub(super) fn thread_for_notification(
    threads: &[SmsThread],
    title: &str,
    text: &str,
    when: i64,
) -> Option<String> {
    let text = text.trim();
    titled(threads, title)
        .min_by_key(|t| (t.snippet.trim() != text, (t.date - when).abs()))
        .map(|t| t.id.clone())
}

/// The conversations with this title: a contact's name, or the number the text came from.
pub(super) fn titled<'a>(threads: &'a [SmsThread], title: &str) -> impl Iterator<Item = &'a SmsThread> {
    let title = title.trim().to_lowercase();
    let is_number = !title.is_empty() && title.chars().all(|c| c.is_ascii_digit() || " +-().".contains(c));
    threads.iter().filter(move |t| {
        title_of(t).trim().to_lowercase() == title
            || (is_number && t.addresses.iter().any(|a| same_number(a, &title)))
    })
}

/// [`thread_for_notification`] from a list that may be older than the notification: only when
/// there's no doubt, as the only one with this title or the only one that shows this text.
pub(super) fn sure_thread_for_notification(threads: &[SmsThread], title: &str, text: &str) -> Option<String> {
    let text = text.trim();
    let only = |mut found: Vec<&SmsThread>| (found.len() == 1).then(|| found.remove(0).id.clone());
    only(titled(threads, title).collect())
        .or_else(|| only(titled(threads, title).filter(|t| t.snippet.trim() == text).collect()))
}

/// The message a notification is about, in `messages` (newest first): the
/// received one with its text, closest to when it was posted. A text long
/// enough for the notification to cut it short still matches by its start.
pub(super) fn message_for_notification(messages: &[SmsMessage], text: &str, when: i64) -> Option<String> {
    let text = text.trim().trim_end_matches('…').trim_end();
    if text.is_empty() {
        return None;
    }
    messages
        .iter()
        .filter(|m| !m.outgoing && m.body.trim().starts_with(text))
        .min_by_key(|m| (m.date - when).abs())
        .map(|m| m.id.clone())
}

/// The last digits of a number, to match "+1 555-0100" with "5550100".
pub(crate) fn digits(number: &str) -> String {
    let all: String = number.chars().filter(char::is_ascii_digit).collect();
    all[all.len().saturating_sub(9)..].to_owned()
}

/// A number's digits without what stands before them (`+`, `00`, a leading 0), and whether they
/// start with the country. `None` for a name or an email address.
fn number_parts(address: &str) -> Option<(String, bool)> {
    let address = address.trim();
    if address.chars().any(|c| c.is_alphabetic() || c == '@') {
        return None;
    }
    let all: String = address.chars().filter(char::is_ascii_digit).collect();
    let (digits, country) = if address.trim_start_matches('(').starts_with('+') {
        (all, true)
    } else if let Some(rest) = all.strip_prefix("00") {
        (rest.to_owned(), true)
    } else {
        (all.trim_start_matches('0').to_owned(), false)
    };
    // Mexico and Argentina: a mobile is written with a 1 or a 9 after the country, or without.
    let extra = country && digits.len() == 13 && (digits.starts_with("521") || digits.starts_with("549"));
    let digits = if extra { format!("{}{}", &digits[..2], &digits[3..]) } else { digits };
    (!digits.is_empty()).then_some((digits, country))
}

/// Whether `a` and `b` are one number (or name, or email address) written in two ways. Stricter
/// than [`digits`], which can't tell +1 212 555 0100 from +1 312 555 0100: a text goes by this.
pub(super) fn same_number(a: &str, b: &str) -> bool {
    match (number_parts(a), number_parts(b)) {
        (Some((a, a_country)), Some((b, b_country))) => {
            let last = |n: &str, count: usize| n[n.len().saturating_sub(count)..].to_owned();
            a == b
                || !(a_country && b_country)
                    && a.len() >= 9
                    && b.len() >= 9
                    && last(&a, 9) == last(&b, 9)
                    && (a.len() == 9 || b.len() == 9 || last(&a, 10) == last(&b, 10))
        }
        (None, None) => a.trim().to_lowercase() == b.trim().to_lowercase(),
        _ => false,
    }
}

/// Whether a conversation with `a` is one with `b`, whatever order a group's numbers come in.
pub(super) fn same_people(a: &[String], b: &[String]) -> bool {
    let all_in = |a: &[String], b: &[String]| a.iter().all(|a| b.iter().any(|b| same_number(a, b)));
    !a.is_empty() && all_in(a, b) && all_in(b, a)
}

/// Whether the conversation `t`, found by a number without its country, is with somebody else
/// than `name`: both are contacts, with other names.
fn is_another_persons(t: &SmsThread, number: &str, name: &str) -> bool {
    let ([address], [theirs]) = (&t.addresses[..], &t.names[..]) else { return false };
    let named = |name: &str| !name.trim().is_empty() && number_parts(name).is_none();
    let written_alike = address.trim() == number.trim() || number_parts(address) == number_parts(number);
    !written_alike
        && named(theirs)
        && named(name)
        && theirs.trim().to_lowercase() != name.trim().to_lowercase()
}

/// [`conversation_with`] one person called `name` ("" when that's not known).
pub(super) fn conversation_with_person<'a>(
    threads: impl IntoIterator<Item = &'a SmsThread>,
    number: &str,
    name: &str,
) -> Option<String> {
    let may_be: Vec<SmsThread> = threads
        .into_iter()
        .filter(|t| t.addresses.len() == 1 && same_number(&t.addresses[0], number))
        .filter(|t| !is_another_persons(t, number, name))
        .cloned()
        .collect();
    conversation_with(&may_be, &[number.to_owned()])
}

/// The conversation with exactly `people`. Of several (a number without its country fits
/// two), the one with the numbers as written, else none: guessing would text a stranger.
pub(super) fn conversation_with<'a>(
    threads: impl IntoIterator<Item = &'a SmsThread>,
    people: &[String],
) -> Option<String> {
    let found: Vec<&SmsThread> = threads.into_iter().filter(|t| same_people(&t.addresses, people)).collect();
    match found[..] {
        [] => None,
        [one] => Some(one.id.clone()),
        _ => found
            .iter()
            .find(|t| {
                t.addresses.len() == people.len()
                    && t.addresses.iter().all(|a| people.iter().any(|p| p.trim() == a.trim()))
            })
            .map(|t| t.id.clone()),
    }
}

/// Reads the conversations and the open one again.
pub fn reload() {
    load_threads();
    if state(|s| s.thread.is_some()) {
        load_messages(None);
    }
}

/// [`reload`], with every conversation listed, not only the first of them: the user asked, or
/// the phone was away.
pub fn refresh() {
    refresh_threads();
    if state(|s| s.thread.is_some()) {
        load_messages(None);
    }
    search_again();
}

/// Closes the open conversation (for writing a new one).
pub fn close_thread() {
    // What came in while it was open was read there.
    if on_screen() {
        save_noted(note_open_seen());
    }
    let (device, left) = state(|s| {
        let left = (s.device, s.thread.clone());
        s.moved();
        s.leave_thread();
        s.compose_to = None;
        s.compose_name = None;
        s.compose_body = None;
        left
    });
    left_chat(device, left.as_deref());
    changed();
    crate::badges::publish();
}

/// Reads the chats kept here, pictures included, away from where the core's
/// events are handed out.
pub(super) static READS: crate::worker::Worker = crate::worker::Worker::new("messages-read");

/// Reads the open chat, on screen again: what came to it meanwhile is read now.
pub(super) fn read_open_chat() {
    if state(|s| s.thread.as_deref().is_some_and(|t| t.starts_with("chat:"))) {
        READS.run(|| {
            load_chat_threads();
            crate::badges::publish();
        });
    }
}

pub fn on_event(event: &NodeEvent) {
    let device = state(|s| s.device);
    match event {
        // Core also sends this after a notification changes stored chats: those are read
        // from the store. Nothing about the phone's texts changed, so they aren't asked for
        // again (#1729), unless it couldn't give them last time and may now.
        // The notification event itself doesn't need another read.
        NodeEvent::SmsChanged { device: d, thread: Some(thread) } if thread.starts_with("chat:") => {
            if Some(*d) == device {
                READS.run(if state(|s| s.list_owed()) { load_threads } else { load_chat_threads });
            }
        }
        NodeEvent::SmsChanged { device: d, .. } => {
            if Some(*d) == device {
                READS.run(|| {
                    load_threads();
                    // load_threads already refreshed an open chat.
                    if state(|s| s.thread.as_deref().is_some_and(|t| !t.starts_with("chat:"))) {
                        load_messages(None);
                    }
                });
            }
            // A code in a new text: copied, or kept for the shortcut that types it.
            if (crate::notifications::auto_copy_otp_enabled() || crate::otp::shortcut_on())
                && !crate::notifications::paused()
                && !crate::platform::session_locked()
                && let Some(node) = core_host::node()
            {
                let dev = *d;
                core_host::spawn(async move {
                    if let Ok(threads) = node.sms_threads(dev, 1).await
                        && let Some(top) = threads.first()
                        && top.unread > 0
                        && let Some(code) = one_time_code(&top.snippet)
                        && crate::otp::just_came(dev, &top.id, &code, top.date)
                    {
                        crate::notifications::otp_received(&code);
                    }
                });
            }
        }
        // A contact added or renamed on the phone: its conversations get the name now.
        NodeEvent::ContactsChanged { device: d } if Some(*d) == device => {
            READS.run(reload);
        }
        // Read again on a new connection, not on another path for the same one: the phone
        // doesn't say what came while it was away, for the open conversation neither.
        NodeEvent::LinkChanged { device: d, link: LinkState::Online { .. } }
            if Some(*d) == device && core_host::link_is_news(d) =>
        {
            // A SIM may have gone from it, or come.
            state(|s| s.sims_loaded = false);
            READS.run(refresh);
        }
        // Its texts were allowed, there or here.
        NodeEvent::Capabilities(matrix)
            if Some(matrix.device) == device
                && matrix.state("messages.sms") == Some(nectarlink_core::FeatureState::Available)
                && state(|s| s.list_refused()) =>
        {
            READS.run(load_threads);
        }
        NodeEvent::DeviceRemoved(d) => {
            messages_local::forget(*d);
            forget_device(*d);
            forget_kept(*d);
            if Some(*d) == device {
                state(|s| *s = s.emptied());
                changed();
            } else if device.is_some() {
                READS.run(reload);
            }
        }
        NodeEvent::LinkChanged { device: d, link: LinkState::Offline { .. } } if Some(*d) == device => {
            let gone = *d;
            READS.run(move || {
                load_chat_threads();
                state(|s| {
                    if s.device == Some(gone) && s.threads.is_empty() && !has_visible_chats(s) {
                        s.status = Status::Offline;
                    }
                });
                changed();
            });
        }
        _ => {}
    }
}

/// The conversation waited for is listed: offers it to the page, which opens it unless
/// something is being written.
pub(super) fn open_pending() {
    match state(State::settle_awaited) {
        Settled::Nothing => {}
        Settled::Offered => changed(),
        Settled::Shown => load_messages(None),
    }
}

/// What came of what [`open_pending`] waited for.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Settled {
    Nothing,
    /// The page is asked, in [`State::arrived`].
    Offered,
    /// The conversation is open already: its messages have the notification's to show.
    Shown,
}

/// A conversation the user waits for, listed now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Arrived {
    /// Tells it from one offered before.
    pub(super) id: i32,
    pub(super) thread: String,
}

/// A number no other call got.
pub(super) fn next_id() -> i32 {
    static NEXT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl State {
    /// The user went somewhere (opened a conversation, started a message, closed one): what
    /// was still on its way to open by itself no longer does.
    pub(super) fn moved(&mut self) {
        self.visit = self.visit.wrapping_add(1);
        self.wanted = None;
        self.wanted_name.clear();
        self.arrived = None;
        self.notification = None;
        self.link_body = None;
    }

    /// Leaves the open conversation, or the new message: its texts are kept for when it's
    /// opened again, with those sent from here that the phone doesn't list; its picture isn't.
    pub(super) fn leave_thread(&mut self) {
        self.leave_window();
        self.at = None;
        let messages = std::mem::take(&mut self.messages);
        if let Some(left) = self.thread.take().filter(|t| !t.starts_with("chat:")) {
            remember_recent(self, left, messages);
        }
        self.chat_messages.clear();
        self.more = false;
        self.at_start = false;
        self.loading_older = false;
        self.read_failed = false;
        self.older_load = self.older_load.wrapping_add(1);
        self.focus_message = None;
        self.staged_attachment = None;
    }

    /// A first text to `to` went out: its conversation opens once listed, unless the user
    /// went anywhere since it was sent (`generation` and `visit`, as they were then).
    pub(super) fn await_sent(&mut self, generation: u64, visit: u64, to: &[String]) -> bool {
        let still = self.generation == generation && self.visit == visit && self.thread.is_none();
        if still {
            if self.wanted.as_deref() != Some(to) {
                self.wanted_name.clear();
            }
            self.wanted = Some(to.to_vec());
        }
        still
    }

    /// The conversation with those waited for, if it's known.
    pub(super) fn wanted_thread(&self) -> Option<String> {
        match self.wanted.as_deref()? {
            [number] => conversation_with_person(self.known_threads(), number, &self.wanted_name),
            to => conversation_with(self.known_threads(), to),
        }
    }

    /// Offers the page the conversation waited for, when it's listed. It never opens here:
    /// only the page knows, at that moment, whether something is being written.
    pub(super) fn settle_awaited(&mut self) -> Settled {
        let noted = self
            .notification
            .as_ref()
            .filter(|n| n.thread.is_none())
            .and_then(|n| thread_for_notification(&self.threads, &n.title, &n.text, n.when));
        if let Some(thread) = noted.as_ref().filter(|t| self.thread.as_ref() == Some(*t))
            && let Some(n) = self.notification.as_mut()
        {
            n.thread = Some(thread.clone());
            return Settled::Shown;
        }
        let Some(thread) = noted.or_else(|| self.wanted_thread()) else { return Settled::Nothing };
        if self.arrived.as_ref().is_some_and(|a| a.thread == thread) {
            return Settled::Nothing;
        }
        self.arrived = Some(Arrived { id: next_id(), thread });
        Settled::Offered
    }

    /// The page agreed to open what was offered as `id`: the conversation, and a clicked
    /// link's text for it. `None` when the user went elsewhere meanwhile.
    pub(super) fn accept_arrived(&mut self, device: DeviceId, id: i32) -> Option<(String, Option<String>)> {
        if self.device != Some(device) {
            return None;
        }
        let thread = self.arrived.take_if(|a| a.id == id)?.thread;
        // A picture was added since: that's writing too.
        if self.staged_attachment.is_some() {
            self.moved();
            return None;
        }
        if let Some(n) = self.notification.as_mut() {
            n.thread = Some(thread.clone());
        }
        Some((thread, self.link_body.take()))
    }
}

/// Opens the conversation offered to the page as `id`.
pub fn open_arrived(device: DeviceId, id: i32) {
    let Some((thread, body)) = state(|s| s.accept_arrived(device, id)) else {
        changed();
        return;
    };
    open_thread(thread.clone());
    if body.is_some() {
        state(|s| {
            if s.device == Some(device) && s.thread.as_ref() == Some(&thread) {
                s.compose_body = body;
            }
        });
        changed();
    }
}

/// The page doesn't open what was offered as `id`: something is being written. It isn't
/// offered again, and a link's text that waited for it isn't put anywhere else.
pub fn drop_arrived(id: i32) {
    let dropped = state(|s| {
        let dropped = s.arrived.as_ref().is_some_and(|a| a.id == id);
        if dropped {
            s.moved();
        }
        dropped
    });
    if dropped {
        changed();
    }
}
