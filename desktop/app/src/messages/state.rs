// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// What the Messages page can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Status {
    /// No phone chosen yet.
    #[default]
    Idle,
    Loading,
    Ready,
    /// The phone isn't connected.
    Offline,
    /// Messages are off for this phone (here or there).
    Off,
    /// The phone doesn't share messages (no permission, or an old app).
    Unsupported,
    Failed,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Idle => "idle",
            Status::Loading => "loading",
            Status::Ready => "ready",
            Status::Offline => "offline",
            Status::Off => "off",
            Status::Unsupported => "unsupported",
            Status::Failed => "failed",
        }
    }

    pub(crate) fn of(error: &Error) -> Status {
        match error {
            Error::Denied => Status::Off,
            Error::Unsupported => Status::Unsupported,
            Error::Offline | Error::NotPaired | Error::Timeout => Status::Offline,
            _ => Status::Failed,
        }
    }
}

/// Whether a phone said no: its texts or calls aren't allowed there, or they're
/// off for it here. Asking again helps only once that changes, which
/// [`NodeEvent::Capabilities`] says.
pub(crate) fn refused(error: &Error) -> bool {
    matches!(error, Error::Denied | Error::Unsupported)
}

/// An image staged in the composer to be sent as an MMS attachment.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct StagedAttachment {
    pub(super) pending: Option<u64>,
    pub(super) name: String,
    pub(super) mime: String,
    pub(super) data: Vec<u8>,
    pub(super) preview_path: Option<PathBuf>,
    pub(super) preview_url: String,
    pub(super) size_text: String,
    pub(super) error: String,
}

#[derive(Debug, Default)]
pub(super) struct State {
    pub(super) device: Option<DeviceId>,
    pub(super) status: Status,
    pub(super) threads: Vec<SmsThread>,
    /// Which [`load_threads`] they're from.
    pub(super) threads_from: u64,
    /// Older ones than the first [`THREADS`] were read too.
    pub(super) paged: bool,
    /// The phone has none after them: an older page brought nothing.
    pub(super) threads_at_end: bool,
    /// An older page is on its way, or couldn't be read since the list was last.
    pub(super) loading_threads: bool,
    pub(super) older_threads_failed: bool,
    /// Conversations that aren't among them, asked for by who they're with or found by a search.
    pub(super) aside: Vec<SmsThread>,
    /// What's looked for in all messages, and what was found.
    pub(super) search: Search,
    /// Why the phone's conversations couldn't be read last time.
    pub(super) threads_error: Option<Error>,
    pub(super) chat_threads: Vec<ChatThreadRecord>,
    /// The open conversation (`chat:...` for MessagingStyle chats, or SMS thread ID).
    pub(super) thread: Option<String>,
    /// Its SMS messages, newest first.
    pub(super) messages: Vec<SmsMessage>,
    /// Its MessagingStyle chat messages, when `thread` starts with `"chat:"`.
    pub(super) chat_messages: Vec<ChatMessageRecord>,
    /// Older messages may exist (SMS threads only).
    pub(super) more: bool,
    /// The conversation's first message is here: an older page brought nothing.
    pub(super) at_start: bool,
    pub(super) loading_older: bool,
    /// The phone couldn't read the open conversation last time, and none of its texts are here.
    pub(super) read_failed: bool,
    /// Monotonic token for older-page loads, bumped when starting one or leaving
    /// a conversation so reopening the same thread drops replies from an earlier visit.
    pub(super) older_load: u64,
    pub(super) sending: bool,
    /// Pictures fetched, by part ID; an empty path for one that came but
    /// isn't a picture the app shows.
    pub(super) pictures: HashMap<String, PathBuf>,
    /// Contact/conversation photos saved, by thread ID.
    pub(super) photos: HashMap<String, PathBuf>,
    /// App icons saved, by Android package name.
    pub(super) app_icons: HashMap<String, PathBuf>,
    /// A number to start a new message with (from Calls, Contacts or a link), until the page
    /// takes it.
    pub(super) compose_to: Option<String>,
    pub(super) compose_name: Option<String>,
    /// Text a clicked link starts the message with (#1057), until the page
    /// puts it in the box of the conversation now open or being written.
    pub(super) compose_body: Option<String>,
    /// Active app filter (`""` = All, `"sms"` = SMS only, or package name).
    pub(super) app_filter: String,
    /// Staged MMS image attachment for the current SMS composer.
    pub(super) staged_attachment: Option<StagedAttachment>,
    /// Conversations read lately, so opening one again is instant while the
    /// phone is asked for what's new. The most recent is last.
    pub(super) recent: Vec<(String, Vec<SmsMessage>)>,
    /// When each conversation was last read here, by thread ID. Android lets only
    /// the default SMS app mark texts read, so the phone keeps counting them.
    pub(super) seen: HashMap<String, i64>,
    /// The SIMs the phone texts from (#474), once asked: again on a new connection, and when a
    /// text on one of them didn't go out.
    pub(super) sims: CallSims,
    pub(super) sims_loaded: bool,
    /// The SIM picked here, by conversation ("" for a new one).
    pub(super) chosen_sims: HashMap<String, String>,
    /// The one for a new message came with a kept text ([`Kept::sim`]), and goes with it.
    pub(super) sim_of_kept: bool,
    /// Counts where the user went here (a conversation opened, a message started, either
    /// closed), so what was asked for before doesn't take them elsewhere.
    pub(super) visit: u64,
    /// The people whose conversation is offered to the page once it's listed.
    pub(super) wanted: Option<Vec<String>>,
    /// The contact's name, when it's one person and the page they were picked on knew it.
    pub(super) wanted_name: String,
    /// That conversation, listed: the page opens it or, with something being written, doesn't.
    pub(super) arrived: Option<Arrived>,
    /// A text notification being opened.
    pub(super) notification: Option<OpenFor>,
    /// A clicked link's text, until the phone's conversations are listed and it's known
    /// whether it goes in one already there or in a new message.
    pub(super) link_body: Option<String>,
    /// Bumped when the phone changes, so late answers are dropped.
    pub(super) generation: u64,
    /// Chat replies that didn't go out, of every phone, kept (marked "Not sent") when the
    /// conversation is read again from the database, which never had them.
    pub(super) failed_replies: Vec<ChatMessageRecord>,
    /// Those of them the phone got and never answered for: they may have gone out.
    pub(super) unsure_replies: HashSet<i64>,
    /// Texts of open or recent conversations that didn't go out, by the ID of their bubble:
    /// kept as the ones to someone new are once the bubble goes with this state.
    pub(super) unsent: Vec<(String, Kept)>,
    /// Those whose bubble just went: [`state`] keeps them.
    pub(super) left: Vec<Kept>,
    /// The found message the open conversation is being opened at, until it's read.
    pub(super) at: Option<SmsFound>,
    /// Its messages are those around one that was found: newer ones aren't here.
    pub(super) window: bool,
    /// The text a notification or a search opened this conversation for, to show and
    /// highlight (SMS threads only).
    pub(super) focus_message: Option<String>,
}

impl State {
    /// An empty state in place of this one, with what wasn't sent still to be kept.
    pub(super) fn emptied(&mut self) -> State {
        State {
            generation: self.generation.wrapping_add(1),
            left: self.take_unsent(),
            failed_replies: std::mem::take(&mut self.failed_replies),
            unsure_replies: std::mem::take(&mut self.unsure_replies),
            ..State::default()
        }
    }

    /// The texts that didn't go out and still say so, not those deleted since or found among
    /// the phone's.
    fn take_unsent(&mut self) -> Vec<Kept> {
        let unsent = std::mem::take(&mut self.unsent);
        let here = |id: &str, device: DeviceId| {
            let recent = self.recent.iter().flat_map(|(_, messages)| messages);
            self.messages
                .iter()
                .chain(recent)
                .any(|m| m.id == id && !messages_local::read(device).message_hidden(&m.thread, &m.id, m.date))
        };
        unsent.into_iter().filter(|(id, text)| here(id, text.device)).map(|(_, text)| text).collect()
    }

    /// The phone's text conversation `id`, listed or known otherwise.
    pub(super) fn conversation(&self, id: &str) -> Option<&SmsThread> {
        self.known_threads().find(|t| t.id == id)
    }

    /// Every text conversation known here.
    pub(super) fn known_threads(&self) -> impl Iterator<Item = &SmsThread> + Clone {
        self.threads.iter().chain(&self.aside)
    }

    /// Whether what the read with this `number` gave is news: not once a later one was here.
    pub(super) fn list_is_newest(&self, number: u64) -> bool {
        number > self.threads_from
    }

    /// Whether the phone may give its conversations now, after it couldn't last time.
    pub(super) fn list_owed(&self) -> bool {
        self.threads_error.as_ref().is_some_and(|e| !refused(e))
    }

    /// Whether the phone didn't allow its conversations to be read last time.
    pub(super) fn list_refused(&self) -> bool {
        self.threads_error.as_ref().is_some_and(refused)
    }
}

/// What was typed and not sent, by `"<device>|<conversation>"` (`""` for a new
/// message), kept while the app runs so a page change doesn't lose it.
static DRAFTS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

/// Keeps `text` as the draft for `key`; an empty one is dropped.
pub fn save_draft(key: String, text: String) {
    let mut drafts = DRAFTS.lock().unwrap_or_else(|e| e.into_inner());
    let drafts = drafts.get_or_insert_default();
    if text.is_empty() {
        drafts.remove(&key);
    } else {
        drafts.insert(key, text);
    }
}

/// The draft kept for `key`, or nothing.
pub fn draft(key: &str) -> String {
    DRAFTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|d| d.get(key).cloned())
        .unwrap_or_default()
}

/// What the open chat `thread` shows of `messages`, oldest first: what came
/// before the conversation was deleted here stays hidden, also when a later
/// notification brings the same messages back into the store.
pub(super) fn shown_chat_messages<'a>(
    messages: &'a [ChatMessageRecord],
    local: &messages_local::Local,
    thread: &str,
) -> Vec<&'a ChatMessageRecord> {
    let mut shown: Vec<&ChatMessageRecord> =
        messages.iter().filter(|m| !local.thread_hidden(thread, m.time_ms)).collect();
    shown.sort_by(|a, b| a.time_ms.cmp(&b.time_ms).then_with(|| a.id.cmp(&b.id)));
    shown
}

/// Shows `messages` read for `thread` of the phone shown, with the replies to it that didn't go
/// out. One that may have is dropped once the chat has it.
pub(super) fn set_chat_messages(s: &mut State, thread: &str, mut messages: Vec<ChatMessageRecord>) {
    let unsure = &s.unsure_replies;
    // Another phone's chat can have the same name.
    let device = s.device;
    let is_here = |reply: &ChatMessageRecord| Some(reply.peer) == device && reply.thread_id == thread;
    s.failed_replies.retain(|reply| {
        !unsure.contains(&reply.id)
            || !is_here(reply)
            || !messages.iter().any(|m| {
                m.self_sent
                    && m.text.trim() == reply.text.trim()
                    && (m.time_ms - reply.time_ms).abs() <= SENT_MATCH_MS
            })
    });
    messages.extend(s.failed_replies.iter().filter(|m| is_here(m)).cloned());
    s.chat_messages = messages;
}

impl State {
    /// The new message goes on with a kept text: on the SIM that was for, not the default.
    pub(super) fn resume_sim(&mut self, sim: Option<String>) {
        self.end_kept_sim();
        if let Some(sim) = sim {
            self.chosen_sims.insert(String::new(), sim);
            self.sim_of_kept = true;
        }
    }

    /// The SIM of the kept text being written, unless another was picked since.
    pub(super) fn kept_sim(&self) -> Option<&String> {
        self.chosen_sims.get("").filter(|_| self.sim_of_kept)
    }

    /// Whether the kept text about to be sent was for a SIM that's gone from the phone: then
    /// it's the user's to say that it goes out on another. Only asked once.
    pub(super) fn lost_kept_sim(&mut self) -> bool {
        let gone = self.thread.is_none()
            && self.sims_loaded
            && self.kept_sim().is_some_and(|sim| !self.sims.sims.iter().any(|s| s.id == *sim));
        if gone {
            self.end_kept_sim();
        }
        gone
    }

    /// That message was sent or set aside: the next new one isn't for its SIM.
    pub(super) fn end_kept_sim(&mut self) {
        if std::mem::take(&mut self.sim_of_kept) {
            self.chosen_sims.remove("");
        }
    }

    /// The SIM a text in the open conversation goes out on: the one picked
    /// here, else the one the conversation last used, else the phone's
    /// default, else the first. `None` with fewer than two SIMs.
    pub(super) fn sim(&self) -> Option<String> {
        // Not known yet whether it's still there: the phone says so if it isn't.
        if self.thread.is_none() && !self.sims_loaded && self.kept_sim().is_some() {
            return self.kept_sim().cloned();
        }
        let sims = &self.sims.sims;
        if sims.len() < 2 {
            return None;
        }
        let listed = |id: &&str| sims.iter().any(|s| s.id == *id);
        let key = self.thread.as_deref().unwrap_or_default();
        self.chosen_sims
            .get(key)
            .map(String::as_str)
            .filter(listed)
            .or_else(|| {
                // Messages are newest first.
                self.thread.as_ref()?;
                self.messages.iter().find_map(|m| m.sim.as_deref().filter(listed))
            })
            .or(self.sims.default.as_deref().filter(listed))
            .or(sims.first().map(|s| s.id.as_str()))
            .map(str::to_owned)
    }
}

/// Whether reading a text conversation here marks it read on the phone too.
pub(super) static MARK_READ_ON_PHONE: AtomicBool = AtomicBool::new(false);

/// Whether Messages is on screen: a conversation left open in a window that's
/// closed to the tray or minimized isn't being read.
static ON_SCREEN: AtomicBool = AtomicBool::new(false);

pub(super) fn on_screen() -> bool {
    ON_SCREEN.load(Ordering::Relaxed)
}

/// Messages came on screen or went off it; on, the open conversation counts as read.
pub fn set_on_screen(on: bool) {
    // Going off: what came while it was open was read there, and only what comes from now on
    // counts. Noted before the badges look at it. Off already, it wasn't read.
    let noted = if on || on_screen() { note_open_seen() } else { None };
    ON_SCREEN.store(on, Ordering::Relaxed);
    if on {
        mark_open_read();
        read_open_chat();
    }
    if core_host::try_host().is_some() {
        save_noted(noted);
        crate::badges::publish();
    }
}

/// Conversations the phone was asked to mark read, as of their latest message:
/// asked once until something newer arrives, unless the ask failed for a reason
/// that may pass (the link was down).
pub(super) static MARKED: Mutex<Option<HashSet<(DeviceId, String, i64)>>> = Mutex::new(None);

pub fn set_mark_read_on_phone(on: bool) {
    MARK_READ_ON_PHONE.store(on, Ordering::Relaxed);
    // Turned on: conversations open or unread now are worth asking about again.
    MARKED.lock().unwrap_or_else(|e| e.into_inner()).take();
    // The page says whether marking unread reaches the phone.
    if let Some(host) = core_host::try_host() {
        host.hub.changed(Changes::MESSAGES);
    }
    if on {
        mark_open_read();
    }
}

/// Whether MessagingStyle app chats (Telegram, WhatsApp, etc.) are shown
/// in the Messages tab alongside SMS (#865).
static SHOW_CHAT_APPS: AtomicBool = AtomicBool::new(true);

pub fn show_chat_apps() -> bool {
    SHOW_CHAT_APPS.load(Ordering::Relaxed)
}

/// Whether a mirrored chat thread from `app` is shown in Messages under the
/// current setting: RCS threads from the phone's SMS app (`SMS_APPS`) always
/// stay visible, while third-party chat apps follow `show_chat_apps_in_messages` (#865).
pub(crate) fn chat_app_visible(app: &str) -> bool {
    show_chat_apps() || SMS_APPS.contains(&app)
}

/// Whether Messages lists the chats of `app`, with the apps `hidden` on this PC.
pub(crate) fn lists_chats_of(app: &str, hidden: &BTreeSet<String>) -> bool {
    !hidden.contains(app) && chat_app_visible(app)
}

pub fn set_show_chat_apps(on: bool) {
    let prev = SHOW_CHAT_APPS.swap(on, Ordering::Relaxed);
    if prev == on {
        return;
    }
    state(|s| {
        if !on {
            if let Some(open) = s.thread.as_deref().filter(|t| t.starts_with("chat:"))
                && s.chat_threads
                    .iter()
                    .find(|c| c.thread_id == open)
                    .is_none_or(|c| !chat_app_visible(&c.app))
            {
                s.thread = None;
                s.focus_message = None;
                s.compose_to = None;
                s.compose_name = None;
                s.messages.clear();
                s.chat_messages.clear();
                s.more = false;
                s.staged_attachment = None;
            }
            if !s.app_filter.is_empty() && s.app_filter != "sms" && !chat_app_visible(&s.app_filter) {
                s.app_filter.clear();
            }
        } else if has_visible_chats(s) && matches!(s.status, Status::Idle | Status::Loading) {
            s.status = Status::Ready;
        }
    });
    if core_host::try_host().is_some() {
        changed();
        crate::badges::publish();
    }
}

pub(super) fn has_visible_chats(s: &State) -> bool {
    s.chat_threads.iter().any(|ct| chat_app_visible(&ct.app))
}

/// Asks the phone to mark the open text conversation read, if the setting is
/// on and it has texts the phone calls unread. The phone says no unless it
/// offers it (Elevated), which is fine: it's asked once per latest message.
pub(super) fn mark_open_read() {
    if !MARK_READ_ON_PHONE.load(Ordering::Relaxed) || !on_screen() {
        return;
    }
    let Some((device, thread, date)) = state(|s| {
        if !s.shows_newest() {
            return None;
        }
        let thread = s.thread.clone().filter(|t| !t.starts_with("chat:"))?;
        let t = s.conversation(&thread).filter(|t| t.unread > 0)?;
        Some((s.device?, thread, t.date))
    }) else {
        return;
    };
    ask_phone_mark_read(device, vec![(thread, date)]);
}

/// Asks the phone to mark `threads` read, each as of its latest message and
/// once until something newer arrives, one at a time. A phone that doesn't
/// offer it won't later, so it isn't asked about the rest; any other failure
/// (the link was down, a timeout) leaves the rest to ask again at the next chance.
pub(super) fn ask_phone_mark_read(device: DeviceId, threads: Vec<(String, i64)>) {
    let to_ask: Vec<(String, i64)> = {
        let mut guard = MARKED.lock().unwrap_or_else(|e| e.into_inner());
        let set = guard.get_or_insert_default();
        threads.into_iter().filter(|(thread, date)| set.insert((device, thread.clone(), *date))).collect()
    };
    if to_ask.is_empty() {
        return;
    }
    let Some(node) = core_host::node() else {
        forget_marked(device, &to_ask);
        return;
    };
    tracing::info!(device = %device.short(), count = to_ask.len(), "asking the phone to mark conversations read");
    core_host::spawn(async move {
        let mut marked = false;
        for (i, (thread, _)) in to_ask.iter().enumerate() {
            if let Err(e) = node.sms_mark_read(device, thread.clone()).await {
                tracing::info!(device = %device.short(), error = %e, "the phone didn't mark a conversation read");
                if !matches!(e, nectarlink_core::Error::Unsupported) {
                    forget_marked(device, &to_ask[i..]);
                }
                break;
            }
            // Shown read here at once; the phone's own list follows.
            state(|s| {
                if s.device == Some(device)
                    && let Some(t) = s.threads.iter_mut().chain(&mut s.aside).find(|t| t.id == *thread)
                {
                    t.unread = 0;
                }
            });
            marked = true;
        }
        if marked {
            changed();
        }
    });
}

/// Lets `threads` be asked about again.
fn forget_marked(device: DeviceId, threads: &[(String, i64)]) {
    let mut guard = MARKED.lock().unwrap_or_else(|e| e.into_inner());
    let set = guard.get_or_insert_default();
    for (thread, date) in threads {
        set.remove(&(device, thread.clone(), *date));
    }
}

/// How many conversations [`State::recent`] keeps.
pub(super) const RECENT_CONVERSATIONS: usize = 16;

static STATE: Mutex<Option<State>> = Mutex::new(None);

pub(super) fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let (out, left) = {
        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let s = guard.get_or_insert_default();
        let out = f(s);
        (out, std::mem::take(&mut s.left))
    };
    // Outside this lock, as they have their own.
    left.into_iter().for_each(keep);
    out
}

pub(super) fn changed() {
    core_host::host().hub.changed(Changes::MESSAGES);
}

/// The badges read which of `device`'s messages are new: the list shows the same.
pub(crate) fn news_changed(device: DeviceId) {
    if state(|s| s.device == Some(device)) {
        changed();
    }
}

/// Drops in-memory SMS threads and messages while the window is closed to the
/// tray; reopening the Messages page reloads them.
pub fn release_idle_resources() {
    let mut released = false;
    state(|s| {
        if !s.sending
            && (s.device.is_some()
                || !s.threads.is_empty()
                || !s.chat_threads.is_empty()
                || !s.messages.is_empty()
                || !s.chat_messages.is_empty())
        {
            *s = s.emptied();
            released = true;
        }
    });
    if released {
        changed();
    }
}

pub(super) fn files_dir() -> PathBuf {
    crate::notifications::images_dir()
}

pub(super) fn is_message_cache_file(name: &str) -> bool {
    name.starts_with("sms-") || name.starts_with("mms-") || name.starts_with("chat-")
}

/// How long pictures, voice notes and people's photos stay on this PC after they were fetched.
/// The guide says so.
const KEEP_FILES: std::time::Duration = std::time::Duration::from_secs(90 * 24 * 3600);

/// Deletes what conversations, calls and contacts left on the disk more than [`KEEP_FILES`] ago;
/// what's shown again is fetched again. Only while no page shows them (at start, and once the
/// window is closed), at most once a day.
pub fn prune_files() {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(24 * 3600)) {
            return;
        }
        *last = Some(std::time::Instant::now());
    }
    let dir = files_dir();
    nectarlink_core::threads::spawn("prune-pictures", move || prune_files_in(&dir, KEEP_FILES));
}

pub(super) fn prune_files_in(dir: &Path, keep: std::time::Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let ours = name.to_str().is_some_and(|n| {
            !is_seen_file(n)
                && (is_message_cache_file(n) || n.starts_with("call-") || n.starts_with("contact-"))
        });
        let old = || {
            let at = entry.metadata().and_then(|m| m.modified());
            at.is_ok_and(|at| at.elapsed().is_ok_and(|age| age > keep))
        };
        if ours && old() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Whether `name` says what was read on a phone ([`seen_file`]), rather than being a picture.
fn is_seen_file(name: &str) -> bool {
    name.starts_with("sms-seen-")
}

/// Clears cached SMS/MMS threads, messages, and downloaded attachment/avatar files on disk.
pub fn clear_cache() {
    clear_files(&files_dir(), None);
    // All of it goes, also what's marked "Not sent".
    state(|s| {
        s.unsent.clear();
        s.failed_replies.clear();
        s.unsure_replies.clear();
    });
    clear_shown(true);
}

/// Deletes the conversations' pictures and other files before the host is started. Which
/// texts were read stays: the phone still has the texts, and all of them would be new again.
pub fn clear_files_at(data_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(data_dir.join("cache").join("images")) else { return };
    for entry in entries.flatten() {
        if entry.file_name().to_str().is_some_and(|n| is_message_cache_file(n) && !is_seen_file(n)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Removes the plain copies of chats' pictures, which the lists show: the pictures are kept
/// sealed in the database, and a list writes what it needs again. At the start and when
/// quitting.
pub fn clear_chat_pictures_at(data_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(data_dir.join("cache").join("images")) else { return };
    for entry in entries.flatten() {
        if entry.file_name().to_str().is_some_and(|n| n.starts_with("chat-avatar-")) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// `device` was unpaired. The files don't say which phone they came from, so all of them go and
/// another open phone fetches its own again; what was read on the other phones stays known.
pub(super) fn forget_device(device: DeviceId) {
    forget_same_texts(device);
    clear_files(&files_dir(), Some(device));
    state(|s| s.failed_replies.retain(|reply| reply.peer != device));
    clear_shown(state(|s| s.device == Some(device)));
}

/// Deletes the messages' files in `dir`, with what was read on every phone, or only on `of`.
pub(super) fn clear_files(dir: &Path, of: Option<DeviceId>) {
    let own_seen = of.map(|device| format!("sms-seen-{device}.json"));
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|n| is_message_cache_file(n)) else { continue };
        if !is_seen_file(name) || own_seen.as_ref().is_none_or(|own| own == name) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn clear_shown(seen_too: bool) {
    state(|s| {
        s.generation = s.generation.wrapping_add(1);
        s.left = s.take_unsent();
        s.threads.clear();
        s.paged = false;
        s.threads_at_end = false;
        s.loading_threads = false;
        s.older_threads_failed = false;
        s.aside.clear();
        s.search = Search::default();
        s.chat_threads.clear();
        s.messages.clear();
        s.window = false;
        s.at = None;
        s.chat_messages.clear();
        s.pictures.clear();
        s.photos.clear();
        s.app_icons.clear();
        s.staged_attachment = None;
        s.more = false;
        s.loading_older = false;
        s.read_failed = false;
        s.recent.clear();
        if seen_too {
            s.seen.clear();
        }
    });
    changed();
}

fn seen_file(device: DeviceId) -> PathBuf {
    // Named like the rest of this cache, so clearing it clears this too.
    files_dir().join(format!("sms-seen-{device}.json"))
}

pub(super) fn load_seen(device: DeviceId) -> HashMap<String, i64> {
    nectarlink_core::state_file::read(&seen_file(device)).or_default()
}

/// What was read here on `device`, by conversation, to the date of the latest message.
pub(crate) fn seen_for(device: DeviceId) -> HashMap<String, i64> {
    state(|s| if s.device == Some(device) { Some(s.seen.clone()) } else { None })
        .unwrap_or_else(|| load_seen(device))
}

/// The conversation being read on `device`: open at its newest messages, and on screen.
pub(crate) fn open_thread_of(device: DeviceId) -> Option<String> {
    if !on_screen() {
        return None;
    }
    state(|s| if s.device == Some(device) && s.shows_newest() { s.thread.clone() } else { None })
}

/// Remembers reading the open conversation up to the latest message listed.
pub(super) fn note_open_seen() -> Option<(DeviceId, HashMap<String, i64>)> {
    state(|s| {
        if !s.shows_newest() {
            return None;
        }
        let thread = s.thread.clone()?;
        let date = s.conversation(&thread)?.date;
        note_seen(s, &thread, date)
    })
}

/// The open conversation went from the messages around a found one to its newest: those are
/// read now.
pub(super) fn read_to_newest() {
    if on_screen() {
        save_noted(note_open_seen());
        mark_open_read();
    }
    crate::badges::publish();
}

/// Saves what [`note_seen`] noted, away from the interface's thread.
pub(super) fn save_noted(noted: Option<(DeviceId, HashMap<String, i64>)>) {
    if let Some((device, seen)) = noted {
        nectarlink_core::threads::spawn("messages-save-seen", move || save_seen(device, &seen));
    }
}

/// Remembers reading `thread`'s messages up to `date`.
pub(super) fn note_seen(s: &mut State, thread: &str, date: i64) -> Option<(DeviceId, HashMap<String, i64>)> {
    if s.seen.get(thread).is_some_and(|seen| *seen >= date) {
        return None;
    }
    s.seen.insert(thread.to_owned(), date);
    Some((s.device?, s.seen.clone()))
}

pub(super) fn save_seen(device: DeviceId, seen: &HashMap<String, i64>) {
    let _ = std::fs::create_dir_all(files_dir());
    if let Err(e) = nectarlink_core::state_file::write_json(&seen_file(device), seen) {
        tracing::debug!(error = %e, "can't save which texts were read");
    }
}

/// Puts `messages`, the conversation being left, among the recent ones.
pub(super) fn remember_recent(s: &mut State, thread: String, messages: Vec<SmsMessage>) {
    s.recent.retain(|(t, _)| *t != thread);
    if !messages.is_empty() {
        s.recent.push((thread, messages));
    }
    if s.recent.len() > RECENT_CONVERSATIONS {
        // Not one with a text from here that the phone doesn't list: it may not have gone out.
        let listed =
            |(_, messages): &(String, Vec<SmsMessage>)| !messages.iter().any(|m| m.id.starts_with("local:"));
        let at = s.recent.iter().position(listed).unwrap_or(0);
        s.recent.remove(at);
    }
}

/// Returns `(cached_sms_threads, cached_sms_messages, attachment_bytes)` for the
/// Data & storage summary in Settings.
pub fn cache_stats() -> (usize, usize, u64) {
    let (threads, messages) = state(|s| (s.threads.len(), s.messages.len()));
    let bytes: u64 = std::fs::read_dir(files_dir())
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name();
            let name_str = name.to_str()?;
            if !is_message_cache_file(name_str) {
                return None;
            }
            let meta = e.metadata().ok()?;
            meta.is_file().then_some(meta.len())
        })
        .sum();
    (threads, messages, bytes)
}
