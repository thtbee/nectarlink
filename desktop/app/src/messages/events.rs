// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Package names of the phone's SMS apps: their notifications open the
/// conversation here when clicked.
pub(super) const SMS_APPS: &[&str] = &[
    "com.google.android.apps.messaging",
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
    pub app: String,
    pub title: String,
    pub text: String,
    /// Unix milliseconds.
    pub when: i64,
    /// The conversation's title, when it came as a chat (RCS).
    pub conversation: Option<String>,
}

/// A text notification being opened, until its message is in view.
pub(super) struct OpenFor {
    pub(super) title: String,
    pub(super) text: String,
    pub(super) when: i64,
    /// Its conversation, once listed.
    pub(super) thread: Option<String>,
}

pub(super) static NOTIFICATION: Mutex<Option<OpenFor>> = Mutex::new(None);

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
    open_device(device);
    match n.conversation.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        // Texts that came as a chat (RCS) have one from their first notification.
        Some(title) => open_thread(nectarlink_core::chat_thread_id(&n.app, title)),
        None => {
            *NOTIFICATION.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(OpenFor { title: n.title, text: n.text, when: n.when, thread: None });
            open_notification_thread();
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
    s.matrices.get(&device).and_then(|m| m.state("messages.sms"))
        == Some(nectarlink_core::FeatureState::Available)
}

/// Opens the waiting notification's conversation, if the phone's list has it
/// yet; the list is read again when a text arrives, so a new one is there soon.
fn open_notification_thread() {
    let Some((title, text, when)) = NOTIFICATION
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .filter(|n| n.thread.is_none())
        .map(|n| (n.title.clone(), n.text.clone(), n.when))
    else {
        return;
    };
    let Some(thread) = state(|s| thread_for_notification(&s.threads, &title, &text, when)) else { return };
    if let Some(n) = NOTIFICATION.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        n.thread = Some(thread.clone());
    }
    open_thread(thread);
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
    let title = title.trim().to_lowercase();
    let number = digits(&title);
    let text = text.trim();
    threads
        .iter()
        .filter(|t| {
            title_of(t).trim().to_lowercase() == title
                || (!number.is_empty()
                    && title.chars().all(|c| c.is_ascii_digit() || " +-().".contains(c))
                    && t.addresses.iter().any(|a| digits(a) == number))
        })
        .min_by_key(|t| (t.snippet.trim() != text, (t.date - when).abs()))
        .map(|t| t.id.clone())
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

/// A new conversation to open once it shows up, by its numbers' digits.
pub(super) static PENDING_OPEN: Mutex<Option<Vec<String>>> = Mutex::new(None);

/// The last digits of a number, to match "+1 555-0100" with "5550100".
pub(crate) fn digits(number: &str) -> String {
    let all: String = number.chars().filter(char::is_ascii_digit).collect();
    all[all.len().saturating_sub(9)..].to_owned()
}

/// A conversation's numbers as [`digits`], sorted and each once, to compare
/// groups whatever order their numbers come in.
pub(super) fn digit_set(numbers: &[String]) -> Vec<String> {
    let mut set: Vec<String> = numbers.iter().map(|n| digits(n)).collect();
    set.sort_unstable();
    set.dedup();
    set
}

/// Reads the conversations and the open one again.
pub fn reload() {
    load_threads();
    if state(|s| s.thread.is_some()) {
        load_messages(None);
    }
}

/// Closes the open conversation (for writing a new one).
pub fn close_thread() {
    PENDING_OPEN.lock().unwrap_or_else(|e| e.into_inner()).take();
    NOTIFICATION.lock().unwrap_or_else(|e| e.into_inner()).take();
    LINK_BODY.lock().unwrap_or_else(|e| e.into_inner()).take();
    // What came in while it was open was read there.
    let seen = state(|s| {
        let thread = s.thread.clone()?;
        let date = s.threads.iter().find(|t| t.id == thread)?.date;
        note_seen(s, &thread, date)
    });
    if let Some((device, seen)) = seen {
        nectarlink_core::threads::spawn("messages-save-seen", move || save_seen(device, &seen));
    }
    state(|s| {
        s.thread = None;
        s.focus_message = None;
        s.compose_to = None;
        s.compose_name = None;
        s.compose_body = None;
        s.messages.clear();
        s.chat_messages.clear();
        s.more = false;
        s.staged_attachment = None;
    });
    changed();
    crate::badges::publish();
}

/// Reads the chats kept here, pictures included, away from where the core's
/// events are handed out.
static READS: crate::worker::Worker = crate::worker::Worker::new("messages-read");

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
                        && now_ms().saturating_sub(top.date) < 60_000
                        && let Some(code) = one_time_code(&top.snippet)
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
        // Read again on a new connection, not on another path for the same one.
        NodeEvent::LinkChanged { device: d, link: LinkState::Online { .. } }
            if Some(*d) == device && core_host::link_is_news(d) =>
        {
            READS.run(load_threads);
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
            // The files don't say which phone they came from, so all of them go
            // and another open phone fetches its own again.
            clear_cache();
            if Some(*d) == device {
                state(|s| *s = State { generation: s.generation.wrapping_add(1), ..State::default() });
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

/// Opens a conversation just started from the PC, once it's listed.
pub(super) fn open_pending() {
    open_notification_thread();
    let Some(wanted) = PENDING_OPEN.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
    let found = state(|s| {
        s.threads
            .iter()
            // The phone lists a group's numbers in an order of its own.
            .find(|t| digit_set(&t.addresses) == wanted)
            .map(|t| t.id.clone())
    });
    if let Some(thread) = found {
        PENDING_OPEN.lock().unwrap_or_else(|e| e.into_inner()).take();
        open_thread(thread);
    }
}
