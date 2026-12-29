// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Which chats read from the messaging app's notifications are texts that are
//! in the list as SMS already (#1632). The phone leaves those out only when a
//! text is in its own list by the time its notification is read, which it often
//! isn't yet, and then the same conversation was here twice.
//!
//! A chat is left out only once every message of it was found in one text
//! conversation with the same person. RCS messages are in no such list, so a chat
//! with even one of them stays, and so does one that couldn't be compared.

use std::time::{Duration, Instant};

use super::*;

/// How long a chat that just got a message waits for it to turn up among the
/// texts before it shows: a text's notification comes first, and the chat would
/// show for a moment and go again.
const GRACE: Duration = Duration::from_secs(8);
/// How far apart a notification and the phone's list date one received text.
const SAME_MS: i64 = 60 * 1000;
/// A message this new may not be among the texts yet.
const JUST_CAME_MS: i64 = 2 * 60 * 1000;
/// One older than this that isn't among the texts never will be.
const SETTLED_MS: i64 = 10 * 60 * 1000;
/// Pages read of a text conversation to find a chat's oldest message.
const PAGES: usize = 3;
/// The shortest start of a cut off text that still says which one it is.
const CUT_CHARS: usize = 20;

/// Where a chat's messages are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Place {
    /// Not compared yet.
    #[default]
    Unknown,
    /// All of them in this text conversation.
    Texts(String),
    /// Not all are texts. `missing`: one that isn't, unless there was no
    /// conversation with the same person to compare with.
    Own { missing: Option<i64> },
}

/// What's known of one chat.
#[derive(Debug, Default)]
struct Known {
    place: Place,
    /// As of this latest message.
    upto: i64,
    /// Its messages found among the texts. They stay found when the text is
    /// deleted on the phone.
    found: HashSet<i64>,
    /// Since when it waits for its newest message to turn up there.
    waiting: Option<Instant>,
}

/// What comparing a chat with the phone's texts gave.
#[derive(Debug, PartialEq, Eq)]
enum Compared {
    All {
        thread: String,
        found: HashSet<i64>,
    },
    /// `message` isn't a text, or not yet when it `just_came`.
    Missing {
        message: Option<i64>,
        just_came: bool,
    },
}

impl Known {
    /// Whether the chat, last changed at `updated`, is left out, and whether it began
    /// to wait now. `coming`: the phone's texts can be read. `listed`: whether a
    /// text conversation is shown already.
    fn left_out(
        &mut self,
        updated: i64,
        now: Instant,
        coming: bool,
        listed: impl Fn(&str) -> bool,
    ) -> (bool, bool) {
        match &self.place {
            Place::Own { .. } => (false, false),
            Place::Texts(thread) if self.upto >= updated => (coming || listed(thread), false),
            _ if !coming => (false, false),
            _ => {
                let began = self.waiting.is_none();
                let since = *self.waiting.get_or_insert(now);
                (now.duration_since(since) < GRACE, began)
            }
        }
    }

    /// Takes what a comparison as of `upto` gave. Returns whether the chat's place
    /// changed, and whether it began to wait.
    fn note(&mut self, upto: i64, compared: Compared, now: Instant) -> (bool, bool) {
        let place = match compared {
            Compared::All { thread, found } => {
                self.found = found;
                Place::Texts(thread)
            }
            Compared::Missing { just_came: true, .. }
                if !matches!(self.place, Place::Own { .. })
                    && self.waiting.is_none_or(|since| now.duration_since(since) < GRACE) =>
            {
                let began = self.waiting.is_none();
                self.waiting.get_or_insert(now);
                return (false, began);
            }
            Compared::Missing { message, .. } => Place::Own { missing: message },
        };
        let newer = matches!(place, Place::Texts(_)) && self.upto < upto;
        let moved = self.place != place || newer;
        self.waiting = None;
        self.upto = upto;
        self.place = place;
        (moved, false)
    }

    /// Whether a chat last changed at `updated` is known to be texts, whatever its messages are.
    fn is_texts(&self, updated: i64) -> bool {
        matches!(self.place, Place::Texts(_)) && self.upto >= updated
    }

    /// Whether a chat last changed at `updated`, with `messages`, is worth comparing (again).
    fn worth_comparing(&self, updated: i64, messages: &[ChatMessageRecord], now_ms: i64) -> bool {
        match &self.place {
            Place::Unknown => true,
            Place::Texts(_) => !self.is_texts(updated),
            Place::Own { missing: None } => true,
            Place::Own { missing: Some(id) } => {
                !messages.iter().any(|m| m.id == *id && now_ms - m.time_ms > SETTLED_MS)
            }
        }
    }
}

/// By phone and chat. Not kept between runs: the phone's texts say it again.
static KNOWN: Mutex<Option<HashMap<(DeviceId, String), Known>>> = Mutex::new(None);

fn known<T>(f: impl FnOnce(&mut HashMap<(DeviceId, String), Known>) -> T) -> T {
    f(KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// A name or number without the marks for its writing direction that a messaging app puts in.
fn plain(name: &str) -> String {
    let marks =
        |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    name.chars().filter(|c| !marks(*c)).map(|c| if c == '\u{a0}' { ' ' } else { c }).collect()
}

/// Whether `text` from a notification, which may have cut it off, is the text `body`.
fn same_text(text: &str, body: &str) -> bool {
    if text.split_whitespace().eq(body.split_whitespace()) {
        return true;
    }
    text.trim_end()
        .strip_suffix('…')
        .map(str::trim)
        .is_some_and(|start| start.chars().count() >= CUT_CHARS && body.trim_start().starts_with(start))
}

/// The chat's messages found in `texts` (one conversation's), each text standing for one
/// message, and the oldest that wasn't found. One in `before` was found earlier.
fn find_among(
    messages: &[ChatMessageRecord],
    before: &HashSet<i64>,
    texts: &[SmsMessage],
) -> Result<HashSet<i64>, i64> {
    let mut taken = HashSet::new();
    let mut found = HashSet::new();
    let mut missing = None;
    let mut in_order: Vec<&ChatMessageRecord> = messages.iter().collect();
    in_order.sort_by_key(|m| (m.time_ms, m.id));
    for m in in_order {
        // One sent from here has this computer's time.
        let apart = if m.self_sent { SENT_MATCH_MS } else { SAME_MS };
        let text = texts
            .iter()
            .filter(|t| t.outgoing == m.self_sent && !taken.contains(t.id.as_str()))
            .filter(|t| (t.date - m.time_ms).abs() <= apart && same_text(&m.text, &t.body))
            .min_by_key(|t| (t.date - m.time_ms).abs());
        if let Some(text) = text {
            taken.insert(text.id.as_str());
            found.insert(m.id);
        } else if before.contains(&m.id) {
            found.insert(m.id);
        } else {
            missing.get_or_insert(m.id);
        }
    }
    missing.map_or(Ok(found), Err)
}

/// The text conversations that could be the chat's: with a contact of its name or with its
/// number, or, for a group, one that everybody who wrote in the chat is in.
fn could_be<'a>(
    threads: &'a [SmsThread],
    chat: &ChatThreadRecord,
    messages: &[ChatMessageRecord],
) -> Vec<&'a SmsThread> {
    let mut names: Vec<String> =
        messages.iter().filter(|m| !m.self_sent).filter_map(|m| m.sender.as_deref()).map(plain).collect();
    names.sort();
    names.dedup();
    if !chat.is_group {
        names.push(plain(&chat.title));
        return threads
            .iter()
            .filter(|t| t.addresses.len() == 1)
            .filter(|t| names.iter().any(|name| titled(std::slice::from_ref(t), name).next().is_some()))
            .collect();
    }
    let is_in = |t: &SmsThread, name: &String| {
        t.addresses
            .iter()
            .any(|address| same_number(address, name) || same_number(&sender_of(t, address), name))
    };
    threads
        .iter()
        .filter(|t| t.addresses.len() > 1 && !names.is_empty() && names.iter().all(|name| is_in(t, name)))
        .collect()
}

/// The texts of `thread` from `since` on, as far as [`PAGES`] go. `None` when the phone
/// didn't give them.
async fn texts_since(
    node: &nectarlink_core::Node,
    device: DeviceId,
    thread: &str,
    since: i64,
) -> Option<Vec<SmsMessage>> {
    let mut texts: Vec<SmsMessage> = Vec::new();
    for _ in 0..PAGES {
        let before = texts.last().map(|m| m.date);
        let page = node.sms_messages(device, thread.to_owned(), before, PAGE).await.ok()?;
        let more = page.len() >= PAGE as usize;
        texts.extend(page);
        if !more || texts.last().is_some_and(|m| m.date < since) {
            break;
        }
    }
    Some(texts)
}

/// Phones whose chats are being compared now.
static COMPARING: Mutex<Option<HashSet<DeviceId>>> = Mutex::new(None);

struct Comparing(DeviceId);

impl Comparing {
    fn begin(device: DeviceId) -> Option<Self> {
        let mut now = COMPARING.lock().unwrap_or_else(|e| e.into_inner());
        // Not `then_some`: a value made and dropped here would wait in `drop` for the lock
        // held here, for good.
        if !now.get_or_insert_default().insert(device) {
            return None;
        }
        Some(Self(device))
    }
}

impl Drop for Comparing {
    fn drop(&mut self) {
        if let Some(now) = COMPARING.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            now.remove(&self.0);
        }
    }
}

/// Compares the messaging app's chats of `device` with `threads`, its texts as just listed,
/// and has the list and the badges follow. Reads only the conversations a chat could be,
/// and only for chats that changed since.
pub(crate) async fn compare_chats(node: &nectarlink_core::Node, device: DeviceId, threads: &[SmsThread]) {
    let Some(_comparing) = Comparing::begin(device) else { return };
    let mut moved = false;
    for chat in node.chat_threads_without_pictures(device) {
        if !SMS_APPS.contains(&chat.app.as_str()) {
            continue;
        }
        let id = (device, chat.thread_id.clone());
        // Asked first: its messages come from the disk, sealed.
        if known(|k| k.get(&id).is_some_and(|k| k.is_texts(chat.updated_ms))) {
            continue;
        }
        let messages = node.chat_messages(device, &chat.thread_id, MAX_CHAT);
        let before = known(|k| {
            let k = k.entry(id.clone()).or_default();
            k.worth_comparing(chat.updated_ms, &messages, now_ms()).then(|| k.found.clone())
        });
        let (Some(before), Some(oldest)) = (before, messages.iter().map(|m| m.time_ms).min()) else {
            continue;
        };
        // Whether `message` (or, with none to compare, all of the chat) may still turn up.
        let just_came = |message: Option<i64>| {
            let sent = message.and_then(|id| messages.iter().find(|m| m.id == id));
            (now_ms() - sent.map_or(oldest, |m| m.time_ms)).abs() < JUST_CAME_MS
        };
        let mut missing: Option<(i64, bool)> = None;
        let mut all = None;
        let mut unread = false;
        for t in could_be(threads, &chat, &messages) {
            let Some(texts) = texts_since(node, device, &t.id, oldest - SENT_MATCH_MS).await else {
                unread = true;
                continue;
            };
            match find_among(&messages, &before, &texts) {
                Ok(found) => {
                    all = Some(Compared::All { thread: t.id.clone(), found });
                    break;
                }
                // Of two people with one name, the one whose text may still be coming.
                Err(message) if !missing.is_some_and(|(_, coming)| coming) => {
                    missing = Some((message, just_came(Some(message))));
                }
                Err(_) => {}
            }
        }
        if all.is_none() && unread {
            // The phone didn't answer: nothing is known, and it shows.
            continue;
        }
        let compared = all.unwrap_or_else(|| match missing {
            Some((message, just_came)) => Compared::Missing { message: Some(message), just_came },
            None => Compared::Missing { message: None, just_came: just_came(None) },
        });
        let (changed, began) =
            known(|k| k.entry(id).or_default().note(chat.updated_ms, compared, Instant::now()));
        moved |= changed;
        if began {
            look_again(device);
        }
    }
    if moved {
        show_again(device);
    }
}

/// The most messages a chat keeps.
const MAX_CHAT: u32 = nectarlink_core::MAX_CHAT_MESSAGES_PER_THREAD as u32;

/// The list and the badges take what's known of `device`'s chats.
fn show_again(device: DeviceId) {
    if state(|s| s.device == Some(device)) {
        READS.run(load_chat_threads);
    }
    crate::badges::publish();
}

/// Once a chat has waited long enough: compared a last time, and shown if it isn't texts.
fn look_again(device: DeviceId) {
    if core_host::try_host().is_none() {
        return;
    }
    core_host::spawn(async move {
        tokio::time::sleep(GRACE).await;
        if let Some(node) = core_host::node()
            && let Ok(threads) = node.sms_threads(device, THREADS).await
        {
            compare_chats(&node, device, &threads).await;
        }
        show_again(device);
    });
}

/// Whether texts of the date `updated` are in a list that ends at `last`, if anywhere.
fn is_within(last: Option<i64>, updated: i64) -> bool {
    last.is_none_or(|last| updated >= last)
}

/// `chats` without those that are texts in the list already. `listed`: whether a text
/// conversation is shown (or counted) now. `open`: the chat that's open, which stays until
/// it's left. `last`: the date where that list ends, if the phone has more: a chat older than
/// that shows, as its texts can't.
pub(super) fn without_texts(
    device: DeviceId,
    mut chats: Vec<ChatThreadRecord>,
    open: Option<&str>,
    last: Option<i64>,
    listed: impl Fn(&str) -> bool,
) -> Vec<ChatThreadRecord> {
    if !chats.iter().any(|c| SMS_APPS.contains(&c.app.as_str())) {
        return chats;
    }
    let refused = state(|s| s.device == Some(device) && s.threads_error.is_some());
    let coming = !refused
        && core_host::try_host().is_some_and(|host| {
            host.hub.read(|s| {
                sms_available(s, device)
                    && s.devices.iter().any(|d| d.id == device && matches!(d.link, LinkState::Online { .. }))
            })
        });
    let now = Instant::now();
    let mut wait = false;
    known(|k| {
        chats.retain(|c| {
            if !SMS_APPS.contains(&c.app.as_str()) || open == Some(c.thread_id.as_str()) {
                return true;
            }
            let known = k.entry((device, c.thread_id.clone())).or_default();
            let coming = coming && is_within(last, c.updated_ms);
            let (out, began) = known.left_out(c.updated_ms, now, coming, &listed);
            wait |= began;
            !out
        });
    });
    if wait {
        look_again(device);
    }
    chats
}

/// The text conversation that has every message of the chat `chat`, if one does.
pub(super) fn texts_of(node: &nectarlink_core::Node, device: DeviceId, chat: &str) -> Option<String> {
    let updated = node.chat_thread(device, chat)?.updated_ms;
    known(|k| match k.get(&(device, chat.to_owned()))? {
        Known { place: Place::Texts(thread), upto, .. } if *upto >= updated => Some(thread.clone()),
        _ => None,
    })
}

/// The chats that are nothing but the texts of `threads`: deleted here, those would come back
/// as chats otherwise.
pub(super) fn chats_of(node: &nectarlink_core::Node, device: DeviceId, threads: &[String]) -> Vec<String> {
    let could: Vec<String> = known(|k| {
        k.iter()
            .filter(|((d, _), k)| *d == device && matches!(&k.place, Place::Texts(t) if threads.contains(t)))
            .map(|((_, chat), _)| chat.clone())
            .collect()
    });
    could.into_iter().filter(|chat| texts_of(node, device, chat).is_some()).collect()
}

/// The chat `left` was open: if it's texts, the list goes on without it.
pub(super) fn left_chat(device: Option<DeviceId>, left: Option<&str>) {
    let (Some(device), Some(left)) = (device, left) else { return };
    let texts = known(|k| {
        k.get(&(device, left.to_owned())).is_some_and(|known| matches!(known.place, Place::Texts(_)))
    });
    if texts {
        READS.run(load_chat_threads);
    }
}

/// `device` was unpaired.
pub(super) fn forget_same_texts(device: DeviceId) {
    known(|k| k.retain(|(d, _), _| *d != device));
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "com.google.android.apps.messaging";
    const NOON: i64 = 1_800_000_000_000;

    fn chat(title: &str, is_group: bool) -> ChatThreadRecord {
        ChatThreadRecord {
            peer: DeviceId([7; 32]),
            thread_id: format!("chat:{APP}:{title}"),
            app: APP.into(),
            app_name: "Messages".into(),
            notification_key: "k".into(),
            reply_action_id: None,
            title: title.into(),
            is_group,
            snippet: String::new(),
            last_sender: None,
            updated_ms: NOON,
            unread: 1,
            active: true,
            avatar: None,
            app_icon: None,
        }
    }

    fn said(id: i64, sender: Option<&str>, text: &str, time_ms: i64) -> ChatMessageRecord {
        ChatMessageRecord {
            id,
            peer: DeviceId([7; 32]),
            thread_id: String::new(),
            sender: sender.map(Into::into),
            text: text.into(),
            time_ms,
            self_sent: sender.is_none(),
            avatar: None,
        }
    }

    fn sms(id: &str, body: &str, date: i64, outgoing: bool) -> SmsMessage {
        SmsMessage {
            id: id.into(),
            thread: "1".into(),
            address: "+15550100".into(),
            body: body.into(),
            date,
            outgoing,
            status: None,
            parts: Vec::new(),
            sim: None,
        }
    }

    fn thread(id: &str, people: &[(&str, &str)]) -> SmsThread {
        SmsThread {
            id: id.into(),
            addresses: people.iter().map(|p| p.1.into()).collect(),
            names: people.iter().map(|p| p.0.into()).collect(),
            snippet: String::new(),
            date: NOON,
            unread: 0,
            fresh: None,
            photo: None,
        }
    }

    fn ids(found: &[&SmsThread]) -> Vec<String> {
        found.iter().map(|t| t.id.clone()).collect()
    }

    fn all(thread: &str) -> Compared {
        Compared::All { thread: thread.into(), found: HashSet::from([1]) }
    }

    #[test]
    fn a_chat_is_texts_only_when_every_message_is_one() {
        let none = HashSet::new();
        let texts = [sms("a", "Hi", NOON, false), sms("b", "On my way", NOON + 5000, true)];
        let chat = [said(1, Some("Ana"), " Hi ", NOON + 900), said(2, None, "On my way", NOON + 200_000)];
        assert_eq!(find_among(&chat, &none, &texts), Ok(HashSet::from([1, 2])));
        // One RCS message among them keeps the whole chat.
        let mixed = [chat[0].clone(), said(3, Some("Ana"), "typing...", NOON + 10_000)];
        assert_eq!(find_among(&mixed, &none, &texts), Err(3));
        // The same words from the other side, or at another time, aren't that text.
        assert_eq!(find_among(&[said(4, None, "Hi", NOON)], &none, &texts), Err(4));
        assert_eq!(find_among(&[said(5, Some("Ana"), "Hi", NOON + SAME_MS + 1)], &none, &texts), Err(5));
        // Each text stands for one message: a second "Hi" came some other way.
        let twice = [said(1, Some("Ana"), "Hi", NOON), said(6, Some("Ana"), "Hi", NOON + 20_000)];
        assert_eq!(find_among(&twice, &none, &texts), Err(6));
        assert_eq!(find_among(&twice, &HashSet::from([1]), &texts), Err(6), "also with the first known");
        // Found before, and since deleted on the phone.
        assert_eq!(find_among(&chat[..1], &HashSet::from([1]), &[]), Ok(HashSet::from([1])));
    }

    #[test]
    fn a_cut_off_text_goes_by_a_long_enough_start() {
        assert!(same_text("Your parcel arrives between…", "Your parcel arrives between 10 and 12"));
        assert!(same_text("two\nlines", "two lines "));
        assert!(!same_text("Yes…", "Yes, and there's more"));
        assert!(!same_text("Your parcel arrives", "Your parcel arrives between 10 and 12"));
    }

    #[test]
    fn a_chat_is_compared_with_the_same_person_only() {
        let threads = [
            thread("1", &[("Ana", "+15550100")]),
            thread("2", &[("Ana", "+15550199")]),
            thread("3", &[("", "+49 170 1234567")]),
            thread("4", &[("Ana", "+15550100"), ("Ben", "+15550102")]),
            thread("5", &[("", "DHL")]),
        ];
        let none = [said(1, None, "x", NOON)];
        // Two contacts of one name: both are looked at, the messages decide.
        assert_eq!(ids(&could_be(&threads, &chat("Ana", false), &none)), ["1", "2"]);
        // The second chat of a name is called "Ana (2)" here; who wrote says who it is.
        let ana = [said(1, Some("Ana"), "x", NOON)];
        assert_eq!(ids(&could_be(&threads, &chat("Ana (2)", false), &ana)), ["1", "2"]);
        // A number, written another way and with marks for its direction.
        let number = chat("\u{202a}0170 1234567\u{202c}", false);
        assert_eq!(ids(&could_be(&threads, &number, &none)), ["3"]);
        assert_eq!(ids(&could_be(&threads, &chat("dhl", false), &none)), ["5"]);
        assert!(could_be(&threads, &chat("Carol", false), &none).is_empty());
        // A group by who wrote in it, whatever it's called; never a chat with one of them.
        let both = [said(1, Some("Ana"), "x", NOON), said(2, Some("+1 555 0102"), "y", NOON)];
        assert_eq!(ids(&could_be(&threads, &chat("Trip", true), &both)), ["4"]);
        let stranger = [said(1, Some("Ana"), "x", NOON), said(2, Some("Cleo"), "y", NOON)];
        assert!(could_be(&threads, &chat("Trip", true), &stranger).is_empty());
        assert!(could_be(&threads, &chat("Trip", true), &none).is_empty(), "nobody known wrote");
    }

    #[test]
    fn a_new_text_never_shows_as_a_chat_and_an_rcs_message_does_after_a_moment() {
        let start = Instant::now();
        let at = |secs| start + Duration::from_secs(secs);
        let shown = |_: &str| true;
        let missing = || Compared::Missing { message: Some(2), just_came: true };

        // A text's notification, before the list has the text: nothing shows meanwhile.
        let mut text = Known::default();
        assert_eq!(text.left_out(NOON, at(0), true, shown), (true, true), "begins to wait");
        assert_eq!(text.note(NOON, missing(), at(1)), (false, false));
        assert_eq!(text.left_out(NOON, at(1), true, shown), (true, false));
        assert_eq!(text.note(NOON, all("1"), at(2)), (true, false));
        assert_eq!(text.left_out(NOON, at(60), true, shown), (true, false));

        // An RCS message in that conversation later: shown once it's sure not to be a text.
        assert_eq!(text.left_out(NOON + 1, at(100), true, shown), (true, true));
        assert_eq!(text.note(NOON + 1, missing(), at(101)), (false, false));
        assert_eq!(text.left_out(NOON + 1, at(108), true, shown), (false, false), "with no answer too");
        assert_eq!(text.note(NOON + 1, missing(), at(108)), (true, false));
        // From then on what comes there shows at once.
        assert_eq!(text.left_out(NOON + 2, at(109), true, shown), (false, false));
    }

    #[test]
    fn a_chat_shows_when_the_texts_cant_be_read_or_arent_there() {
        let now = Instant::now();
        let mut new = Known::default();
        assert_eq!(new.left_out(NOON, now, false, |_| true), (false, false), "texts not allowed, or offline");
        let mut texts = Known::default();
        texts.note(NOON, all("1"), now);
        assert!(texts.left_out(NOON, now, false, |t| t == "1").0, "offline, with the texts still listed");
        assert!(!texts.left_out(NOON, now, false, |_| false).0, "offline, and no texts listed");
        // An old message that isn't a text needs no waiting.
        let old = Compared::Missing { message: Some(2), just_came: false };
        assert_eq!(new.note(NOON, old, now), (true, false));
        assert!(!new.left_out(NOON, now, true, |_| true).0);
    }

    #[test]
    fn only_what_could_have_changed_is_compared_again() {
        let now = Instant::now();
        let messages = [said(2, Some("Ana"), "x", NOON)];
        let later = NOON + SETTLED_MS + 1;
        let mut k = Known::default();
        assert!(k.worth_comparing(NOON, &messages, NOON));
        k.note(NOON, Compared::Missing { message: Some(2), just_came: false }, now);
        assert!(k.worth_comparing(NOON, &messages, NOON + 1000), "the text may come late");
        assert!(!k.worth_comparing(NOON + 5, &messages, later), "an RCS chat costs nothing");
        assert!(k.worth_comparing(NOON + 5, &[], later), "that message was deleted here");
        k.note(NOON, Compared::Missing { message: None, just_came: false }, now);
        assert!(k.worth_comparing(NOON, &messages, later), "no conversation of theirs was listed");
        k.note(NOON, all("1"), now);
        assert!(!k.worth_comparing(NOON, &messages, later));
        assert!(k.worth_comparing(NOON + 1, &messages, later));
        assert!(k.is_texts(NOON) && !k.is_texts(NOON + 1), "without its messages");
    }

    /// 60 others got newer texts: a person whose conversation isn't listed any more is on the
    /// page as a chat, rather than not at all.
    #[test]
    fn a_chat_shows_when_its_texts_are_past_the_end_of_the_list() {
        let list = |count: i64| last_listed((0..count).map(|n| NOON - n));
        assert_eq!(list(i64::from(THREADS) - 1), None, "all of them: deleted on the phone, it stays away");
        let last = list(i64::from(THREADS));
        assert_eq!(last, Some(NOON - i64::from(THREADS) + 1));
        assert!(is_within(None, 0) && is_within(last, NOON));
        let old = NOON - 1000;
        let mut texts = Known::default();
        texts.note(old, all("1"), Instant::now());
        assert_eq!(texts.left_out(old, Instant::now(), is_within(last, old), |_| false), (false, false));
        assert!(texts.left_out(old, Instant::now(), is_within(last, old), |_| true).0, "listed all the same");
    }

    #[test]
    fn a_second_comparison_of_a_phone_is_refused_and_never_waits() {
        // On a thread of its own, so one that waits for good fails here instead of hanging the run.
        let refused = || {
            let (answer, answered) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = answer.send(Comparing::begin(DeviceId([78; 32])).is_none());
            });
            answered.recv_timeout(Duration::from_secs(10))
        };
        let first = Comparing::begin(DeviceId([78; 32]));
        assert!(first.is_some());
        assert_eq!(refused(), Ok(true));
        assert_eq!(refused(), Ok(true), "a refused one doesn't end the first");
        drop(first);
        assert_eq!(refused(), Ok(false));
    }

    #[test]
    fn the_list_and_the_counts_get_the_chats_without_the_texts() {
        let device = DeviceId([77; 32]);
        let (texts, rcs) = (chat("Ana", false), chat("Ben", false));
        let other = ChatThreadRecord { app: "com.whatsapp".into(), ..chat("Ana", false) };
        let now = Instant::now();
        known(|k| {
            k.entry((device, texts.thread_id.clone())).or_default().note(NOON, all("1"), now);
            let missing = Compared::Missing { message: Some(1), just_came: false };
            k.entry((device, rcs.thread_id.clone())).or_default().note(NOON, missing, now);
        });
        let list = vec![texts.clone(), rcs.clone(), other.clone()];
        let left = without_texts(device, list.clone(), None, None, |t| t == "1");
        assert_eq!(left, [rcs, other], "another app's chat is never compared");
        assert_eq!(
            without_texts(device, list.clone(), None, None, |_| false),
            list,
            "not without the texts themselves"
        );
        let open = Some(texts.thread_id.as_str());
        assert_eq!(without_texts(device, list.clone(), open, None, |_| true), list, "the open one stays");
        forget_same_texts(device);
        assert_eq!(without_texts(device, list.clone(), None, None, |_| true), list);
    }
}
