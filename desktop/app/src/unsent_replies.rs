// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A reply that didn't reach the phone: a system notification says so, with what was written,
//! as the NectarLink window is seldom open when a pop-up is answered. The words stay here
//! while the app runs, for its Copy button. They're never logged.

use std::{
    collections::VecDeque,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use crate::{
    bridge::app::show_message,
    i18n::tr,
    platform::toast::{self, Toast, ToastEvent},
};

/// Toast group of these.
pub const TOAST_GROUP: &str = "unsent-reply";
const ACTION_COPY: &str = "copy";
/// The most kept to copy.
const MOST: usize = 20;

static KEPT: Mutex<VecDeque<(String, String)>> = Mutex::new(VecDeque::new());

fn kept<T>(f: impl FnOnce(&mut VecDeque<(String, String)>) -> T) -> T {
    f(&mut KEPT.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Keeps `text`: the key its notification has. Never one of an earlier run, whose
/// notification may still be in the system's list.
fn keep(text: &str) -> String {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let key = format!("{now}-{}", LAST.fetch_add(1, Ordering::Relaxed));
    kept(|all| {
        all.push_back((key.clone(), text.to_owned()));
        while all.len() > MOST {
            all.pop_front();
        }
    });
    key
}

fn text_of(key: &str) -> Option<String> {
    kept(|all| all.iter().find(|(k, _)| k == key).map(|(_, text)| text.clone()))
}

/// Says that `text` didn't go out, and why (`problem`), or with `unsure` that it may not have.
/// From any thread.
pub fn tell(problem: String, unsure: bool, text: String) {
    // Asking the system can take a moment.
    nectarlink_core::threads::spawn("unsent-reply", move || {
        #[cfg(not(target_os = "linux"))]
        if !toast::enabled() {
            // The system shows none of ours: in the window then.
            crate::bridge::app::request_activation();
            return crate::bridge::app::show_message_to_copy(problem, text);
        }
        let locked = crate::platform::session_locked();
        toast::show(notice(keep(&text), problem, unsure, &text, locked));
    });
}

/// [`tell`], for a text that stays in its conversation marked as not sent: a short message
/// does while the window is there to show it.
pub fn tell_if_unseen(problem: String, unsure: bool, text: String) {
    if crate::core_stop::window_shown() {
        show_message(problem);
    } else {
        tell(problem, unsure, text);
    }
}

fn notice(key: String, problem: String, unsure: bool, text: &str, locked: bool) -> Toast {
    let text = text.trim();
    let title = if unsure {
        tr!("MessagesPage", "May not have gone out. Check on the phone.")
    } else {
        tr!("ChatNote", "Not sent")
    };
    Toast {
        device: TOAST_GROUP.into(),
        key,
        title,
        // What was written isn't for a lock screen.
        body: if text.is_empty() || locked { problem } else { format!("{problem}\n{text}") },
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: if text.is_empty() {
            Vec::new()
        } else {
            vec![(ACTION_COPY.into(), tr!("Chat", "Copy text"))]
        },
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: true,
    }
}

/// What the user did with one. Clicked, it copies the text too: it's gone from the screen then.
pub fn on_toast(event: &ToastEvent) {
    match event {
        ToastEvent::Opened { key, .. } => {
            crate::bridge::app::request_activation();
            if let Some(text) = text_of(key).filter(|text| !text.trim().is_empty()) {
                copy(&text);
            }
        }
        ToastEvent::Action { key, action, .. } if action == ACTION_COPY => match text_of(key) {
            Some(text) => copy(&text),
            // From an earlier run.
            None => show_message(tr!("App", "Couldn't copy to the clipboard.")),
        },
        _ => {}
    }
}

pub fn copy(text: &str) {
    match crate::platform::clipboard::write(text) {
        Ok(()) => show_message(tr!("App", "Copied to clipboard.")),
        Err(reason) => {
            tracing::warn!(reason, "can't copy a reply that wasn't sent");
            show_message(tr!("App", "Couldn't copy to the clipboard."));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_that_wasnt_sent_is_said_with_its_words_and_can_be_copied() {
        let key = keep("On my way");
        let toast = notice(key.clone(), "The phone isn't connected.".into(), false, "On my way", false);
        assert_eq!((toast.device.as_str(), toast.title.as_str()), (TOAST_GROUP, "Not sent"));
        assert_eq!(toast.body, "The phone isn't connected.\nOn my way");
        assert_eq!(toast.actions, [(ACTION_COPY.to_owned(), "Copy text".to_owned())]);
        assert!(toast.persistent, "it waits for the user");
        assert_eq!(text_of(&toast.key).as_deref(), Some("On my way"));

        let unsure = notice(key.clone(), "No answer.".into(), true, "On my way", false);
        assert!(unsure.title.starts_with("May not have gone out"));
        let locked = notice(key, "No answer.".into(), true, "On my way", true);
        assert_eq!(locked.body, "No answer.", "not on a lock screen");
        assert_eq!(locked.actions.len(), 1);
        assert!(notice("k".into(), "No answer.".into(), false, " ", false).actions.is_empty(), "a picture");

        // Each has its own words, and only so many are kept.
        let first = keep("first");
        let later: Vec<String> = (0..MOST).map(|n| keep(&n.to_string())).collect();
        assert_eq!(text_of(&first), None);
        assert_eq!(text_of(&later[0]).as_deref(), Some("0"));
    }
}
