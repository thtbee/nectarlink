// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Looking for a text in all of the phone's messages. The phone looks (`sms.search`): nothing is
//! kept here but what's shown. What's looked for and found never goes into the log.

use super::*;

/// Fewer letters than this find too much to be of use.
const MIN_CHARS: usize = 2;
/// Messages asked for at a time.
const PAGE_FOUND: u32 = 50;
/// How much is read past a found message to show what came after it: as much as still leaves it
/// among the [`PAGE`] messages that come back.
const AFTER_FOUND_MS: [i64; 3] = [24 * 3600 * 1000, 3600 * 1000, 1000];

/// How looking for a text goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Searching {
    /// Nothing is looked for.
    #[default]
    Idle,
    Busy,
    Done,
    /// The phone isn't connected.
    Offline,
    /// Its app is from before this, or it's an iPhone.
    Unsupported,
    Failed,
}

impl Searching {
    pub fn as_str(self) -> &'static str {
        match self {
            Searching::Idle => "",
            Searching::Busy => "searching",
            Searching::Done => "done",
            Searching::Offline => "offline",
            Searching::Unsupported => "unsupported",
            Searching::Failed => "failed",
        }
    }

    fn of(error: &Error) -> Self {
        match error {
            Error::Unsupported => Searching::Unsupported,
            Error::Offline | Error::NotPaired => Searching::Offline,
            _ => Searching::Failed,
        }
    }
}

#[derive(Default)]
pub(super) struct Search {
    pub(super) text: String,
    /// Newest first.
    pub(super) found: Vec<SmsFound>,
    pub(super) state: Searching,
    /// The phone has no more, or couldn't say.
    at_end: bool,
    loading_more: bool,
    /// Tells the answer to this one from one to a search before it.
    number: u64,
}

/// Never prints what's looked for.
impl std::fmt::Debug for Search {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Search")
            .field("state", &self.state)
            .field("found", &self.found.len())
            .finish_non_exhaustive()
    }
}

impl Search {
    pub(super) fn may_have_more(&self) -> bool {
        self.state == Searching::Done && !self.at_end && !self.loading_more
    }
}

/// What to ask the phone: the search's number, the text, and after which message.
type Ask = (u64, String, Option<SmsPlace>);

impl State {
    /// Starts to look for `text`, or stops with too little of it. What to ask, if anything.
    pub(super) fn start_search(&mut self, text: &str) -> Option<Ask> {
        let mut text = text.trim().replace(char::is_control, " ");
        text.truncate(text.floor_char_boundary(nectarlink_core::SMS_MAX_SEARCH_BYTES));
        let number = self.search.number.wrapping_add(1);
        if text.chars().count() < MIN_CHARS {
            self.search = Search { number, ..Search::default() };
            self.prune_aside();
            return None;
        }
        // Those found that still have it stay until the phone has answered.
        let mut found = std::mem::take(&mut self.search.found);
        let folded = text.to_lowercase();
        found.retain(|f| f.text.to_lowercase().contains(&folded));
        self.search =
            Search { text: text.clone(), found, state: Searching::Busy, number, ..Search::default() };
        Some((number, text, None))
    }

    /// What to ask for more of the same.
    pub(super) fn search_on(&mut self) -> Option<Ask> {
        if !self.search.may_have_more() {
            return None;
        }
        let last = self.search.found.last()?.place();
        self.search.loading_more = true;
        Some((self.search.number, self.search.text.clone(), Some(last)))
    }

    /// Takes the phone's answer to `ask`: the messages, and the conversations they're in.
    pub(super) fn take_found(
        &mut self,
        ask: &Ask,
        result: Result<(Vec<SmsFound>, Vec<SmsThread>), Searching>,
    ) -> bool {
        let (number, _, after) = ask;
        if self.search.number != *number {
            return false;
        }
        self.search.loading_more = false;
        match result {
            Ok((found, threads)) => {
                self.search.at_end = found.len() < PAGE_FOUND as usize;
                self.search.state = Searching::Done;
                if after.is_none() {
                    self.search.found.clear();
                }
                self.search.found.extend(found);
                self.know(threads);
                self.prune_aside();
            }
            // What was found stays; the rest isn't asked for again and again.
            Err(_) if after.is_some() => self.search.at_end = true,
            Err(state) => {
                self.search.found.clear();
                self.search.state = state;
            }
        }
        true
    }

    /// What was found, for the page, without what was deleted here.
    pub(super) fn found_json(&self, local: &messages_local::Local) -> Value {
        self.search
            .found
            .iter()
            .filter(|f| !local.message_hidden(&f.thread, &f.message, f.date))
            .filter_map(|f| {
                let t = self.conversation(&f.thread)?;
                Some(json!({
                    "id": f.message,
                    "thread": f.thread,
                    "title": title_of(t),
                    "group": t.addresses.len() > 1,
                    "photo": self.photos.get(&f.thread).map(|p| crate::icons::file_url(p)).unwrap_or_default(),
                    "text": f.text,
                    "date": f.date,
                    "outgoing": f.outgoing,
                }))
            })
            .collect()
    }

    /// The open conversation shows `at`, one of its messages, or the newest. What it has is read
    /// again if that's not here.
    pub(super) fn show_at(&mut self, at: Option<SmsFound>) {
        match at {
            Some(at) if self.messages.iter().any(|m| m.id == at.message) => {
                self.focus_message = Some(at.message);
                self.at = None;
            }
            at => {
                self.leave_window();
                if at.is_some() {
                    self.focus_message = None;
                }
                self.at = at;
            }
        }
    }

    /// Whether the open conversation shows its newest messages. Around a found one it doesn't:
    /// what came since isn't read by that.
    pub(super) fn shows_newest(&self) -> bool {
        self.at.is_none() && !self.window
    }

    /// Lets go of the messages around a found one: the newest are to come, and there would be a
    /// gap between the two. Those sent from here stay. Whether there were any.
    pub(super) fn leave_window(&mut self) -> bool {
        let left = std::mem::take(&mut self.window);
        if left {
            self.messages.retain(|m| m.id.starts_with("local:"));
            self.focus_message = None;
            self.at_start = false;
            self.more = false;
        }
        left
    }
}

/// Looks for `text` in all messages of `device`, the phone shown; too little of it ends that.
pub fn search(device: DeviceId, text: &str) {
    let Some((generation, ask)) =
        state(|s| (s.device == Some(device)).then(|| (s.generation, s.start_search(text))))
    else {
        return;
    };
    changed();
    if let Some(ask) = ask {
        ask_phone(device, generation, ask);
    }
}

/// Looks for the same again: the phone is back, or the user wants everything read again.
pub(super) fn search_again() {
    let again =
        state(|s| (s.search.state != Searching::Idle).then(|| Some((s.device?, s.search.text.clone()))));
    if let Some((device, text)) = again.flatten() {
        search(device, &text);
    }
}

/// Reads more of what's found.
pub fn load_more_found() {
    let ask = state(|s| Some((s.device?, s.generation, s.search_on()?)));
    if let Some((device, generation, ask)) = ask {
        changed();
        ask_phone(device, generation, ask);
    }
}

fn ask_phone(device: DeviceId, generation: u64, ask: Ask) {
    let Some(node) = core_host::node() else {
        state(|s| s.take_found(&ask, Err(Searching::Offline)));
        changed();
        return;
    };
    core_host::spawn(async move {
        let result = node.sms_search(device, ask.1.clone(), ask.2.clone(), PAGE_FOUND).await;
        let (result, photos) = match result {
            Ok(mut results) => {
                let photos = take_photos(device, &mut results.threads);
                (Ok((results.found, results.threads)), photos)
            }
            Err(e) => {
                tracing::debug!(error = %e, "can't search the phone's messages");
                (Err(Searching::of(&e)), HashMap::new())
            }
        };
        let taken = state(|s| {
            let taken = s.generation == generation && s.take_found(&ask, result);
            if taken {
                s.photos.extend(photos);
            }
            taken
        });
        if taken {
            changed();
        }
    });
}

/// Opens the conversation of the found `message` of `device`, with it in view.
pub fn open_found(device: DeviceId, message: &str) {
    let found = state(|s| {
        let found = s.search.found.iter().find(|f| f.message == message);
        found.filter(|_| s.device == Some(device)).cloned()
    });
    if let Some(found) = found {
        open_at(found.thread.clone(), Some(found));
    }
}

/// Goes from the messages around a found one to the newest of the open conversation.
pub fn show_newest() {
    if state(|s| s.leave_window()) {
        changed();
        load_messages(None);
        read_to_newest();
    }
}

/// The messages of `at`'s conversation with it among them, and whether newer ones are missing:
/// the newest when it's one of those, or is gone, else those up to some time after it.
pub(super) async fn read_around(
    node: &nectarlink_core::Node,
    device: DeviceId,
    at: &SmsFound,
) -> Result<(Vec<SmsMessage>, bool), Error> {
    let has = |page: &[SmsMessage]| page.iter().any(|m| m.id == at.message);
    let newest = node.sms_messages(device, at.thread.clone(), None, PAGE).await?;
    if has(&newest) {
        return Ok((newest, false));
    }
    for after in AFTER_FOUND_MS {
        let before = at.date.saturating_add(after);
        let page = node.sms_messages(device, at.thread.clone(), Some(before), PAGE).await?;
        if has(&page) {
            return Ok((page, true));
        }
    }
    Ok((newest, false))
}
