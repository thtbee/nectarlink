// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! macOS notifications through `UNUserNotificationCenter` (`mac_notify.mm`):
//! buttons (Answer and Decline on a call), a reply field, progress updated in
//! place, removal when the phone clears one, and Focus applied by macOS.
//!
//! What macOS allows decides how one shows. Allowed: through the centre.
//! Turned off for NectarLink by the user: not at all (the feed still has it,
//! and Home says notifications are off). Not asked yet: macOS is asked, and
//! they wait for the answer. Not to be had (a build run from a terminal has
//! no app bundle, or asking failed): as a plain AppleScript notification.

use std::{
    collections::HashMap,
    ffi::{CStr, CString, c_char},
    path::PathBuf,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use serde_json::{Value, json};

use crate::i18n::tr;

#[allow(dead_code)]
pub const AUMID: &str = "com.thtbee.nectarlink";
pub const CALL_ANSWER: &str = "answer";
pub const CALL_DECLINE: &str = "decline";
pub const CALL_END: &str = "end";

/// What NectarLink's own notifications say they're from; macOS shows the
/// app's name already, so it isn't repeated under the title.
const APP_NAME: &str = "NectarLink";

/// The most buttons a notification gets, besides a reply field.
const MAX_ACTIONS: usize = 4;

/// The most notifications kept waiting while what macOS allows is read.
const MAX_WAITING: usize = 16;

/// The most notifications with progress kept for updating in place.
const MAX_SHOWN: usize = 64;

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToastEvent {
    Opened { device: String, key: String },
    Action { device: String, key: String, action: String },
    Reply { device: String, key: String, action: String, text: String },
    Dismissed { device: String, key: String },
}

#[allow(dead_code)]
#[derive(Clone)]
pub struct Toast {
    pub device: String,
    pub key: String,
    pub title: String,
    pub body: String,
    pub attribution: String,
    pub icon: Option<PathBuf>,
    pub image: Option<PathBuf>,
    pub actions: Vec<(String, String)>,
    pub reply: Option<(String, String)>,
    pub silent: bool,
    pub progress: Option<Progress>,
    pub call: bool,
    /// Stays on screen on platforms that allow it (macOS leaves banner vs.
    /// alert style to the user in System Settings › Notifications).
    pub persistent: bool,
}

impl std::fmt::Debug for Toast {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Toast").field("device", &self.device).finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    pub status: String,
    pub value: Option<f64>,
    pub label: String,
}

type OnEvent = Box<dyn Fn(ToastEvent) + Send + Sync>;
static ON_EVENT: OnceLock<OnEvent> = OnceLock::new();
/// Notifications play a sound (Settings › Notifications, #1102).
static SOUND: AtomicBool = AtomicBool::new(true);

#[allow(unsafe_code)]
unsafe extern "C" {
    /// Starts listening and reads what macOS allows; false without an app bundle.
    fn nl_mac_notify_start(
        on_event: extern "C" fn(i32, *const c_char, *const c_char, *const c_char, *const c_char),
        on_status: extern "C" fn(i32),
    ) -> bool;
    /// What macOS allows (see [`Allowed::from_code`]).
    fn nl_mac_notify_status() -> i32;
    /// Reads what macOS allows again.
    fn nl_mac_notify_refresh();
    /// Asks the user, once a run.
    fn nl_mac_notify_request();
    /// Shows a notification from a [`request_json`] request.
    fn nl_mac_notify_post(request_json: *const c_char);
    fn nl_mac_notify_remove(identifier: *const c_char);
    /// Removes every notification of a device (its toast group).
    fn nl_mac_notify_remove_group(device: *const c_char);
}

/// What macOS allows NectarLink.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Allowed {
    /// Not read yet: just started.
    Checking,
    NotAsked,
    Yes,
    /// Turned off for NectarLink in System Settings.
    No,
    /// No app bundle, or asking failed.
    Unavailable,
}

impl Allowed {
    /// From `nl_mac_notify_status`'s number.
    fn from_code(code: i32) -> Allowed {
        match code {
            -1 => Allowed::Checking,
            0 => Allowed::NotAsked,
            1 => Allowed::Yes,
            2 => Allowed::No,
            _ => Allowed::Unavailable,
        }
    }
}

/// How a notification shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    /// Through the notification centre.
    Centre,
    /// Kept until what macOS allows is known, or the user answers.
    Wait,
    /// As a plain AppleScript notification.
    AppleScript,
    /// Not at all: the user turned NectarLink's notifications off.
    Nowhere,
}

fn route(allowed: Allowed) -> Route {
    match allowed {
        Allowed::Checking | Allowed::NotAsked => Route::Wait,
        Allowed::Yes => Route::Centre,
        Allowed::No => Route::Nowhere,
        Allowed::Unavailable => Route::AppleScript,
    }
}

#[allow(unsafe_code)]
fn allowed_now() -> Allowed {
    // SAFETY: reads a number; no arguments.
    Allowed::from_code(unsafe { nl_mac_notify_status() })
}

#[derive(Default)]
struct State {
    /// Notifications with progress shown through the centre, by identifier:
    /// what an update rebuilds.
    shown: HashMap<String, Toast>,
    /// Waiting while what macOS allows is read, oldest first.
    waiting: Vec<Toast>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(State::default))
}

/// The identifier of a device's notification `key`, unique per notification.
fn identifier(device: &str, key: &str) -> String {
    format!("{device}\u{1f}{key}")
}

/// What the user did, from `mac_notify.mm`'s numbers: 0 opened, 1 a button,
/// 2 a reply, 3 cleared.
fn event_from(kind: i32, device: String, key: String, action: String, text: String) -> Option<ToastEvent> {
    match kind {
        0 => Some(ToastEvent::Opened { device, key }),
        1 => Some(ToastEvent::Action { device, key, action }),
        2 => Some(ToastEvent::Reply { device, key, action, text }),
        3 => Some(ToastEvent::Dismissed { device, key }),
        _ => None,
    }
}

/// A notification the user cleared stays away: its progress no longer updates it.
fn forget_cleared(state: &mut State, event: &ToastEvent) {
    if let ToastEvent::Dismissed { device, key } = event {
        state.shown.remove(&identifier(device, key));
    }
}

#[allow(unsafe_code)]
extern "C" fn on_native_event(
    kind: i32,
    device: *const c_char,
    key: *const c_char,
    action: *const c_char,
    text: *const c_char,
) {
    let owned = |p: *const c_char| {
        if p.is_null() {
            String::new()
        } else {
            // SAFETY: a NUL-terminated string that lives through this call.
            unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
        }
    };
    let Some(event) = event_from(kind, owned(device), owned(key), owned(action), owned(text)) else { return };
    // Never unwinds into Objective-C.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        state(|s| forget_cleared(s, &event));
        if let Some(handler) = ON_EVENT.get() {
            handler(event);
        }
    }));
}

/// What macOS allows changed: what waited shows now, the way it allows.
extern "C" fn on_native_status(_status: i32) {
    let _ = std::panic::catch_unwind(show_waiting);
}

/// Shows what waited for what macOS allows, once that's known. Read as not
/// asked yet with notifications waiting (they came in while it was being
/// read at start): macOS is asked now.
fn show_waiting() {
    if route(allowed_now()) == Route::Wait {
        if !state(|s| s.waiting.is_empty()) {
            ask_once();
        }
        return;
    }
    for toast in state(|s| std::mem::take(&mut s.waiting)) {
        show(toast);
    }
}

#[allow(unsafe_code)]
pub fn enabled() -> bool {
    // The user may have just turned them on or off: read again for next time.
    // SAFETY: no arguments; does nothing without an app bundle.
    unsafe { nl_mac_notify_refresh() };
    allowed_now() != Allowed::No
}

pub fn set_process_id() {}

/// Whether notifications that pop up play a sound. A call rings either way.
pub fn set_sound(on: bool) {
    SOUND.store(on, Ordering::Relaxed);
}

/// The app has no pop-ups of its own here (`crate::own_popups::why_not`).
pub fn play_sound() {}

pub fn unregister() {}

#[allow(unsafe_code)]
pub fn start(_icon: PathBuf, on_event: impl Fn(ToastEvent) + Send + Sync + 'static) {
    let _ = ON_EVENT.set(Box::new(on_event));
    // SAFETY: two functions that live as long as the program.
    if !unsafe { nl_mac_notify_start(on_native_event, on_native_status) } {
        tracing::info!("not in an app bundle: notifications show through AppleScript");
    }
}

pub fn show(toast: Toast) {
    match route(allowed_now()) {
        Route::Centre => post(&toast, false),
        Route::Wait => {
            // Not asked yet: macOS asks now, and these show once it's answered.
            ask_once();
            state(|s| {
                s.waiting.retain(|t| t.device != toast.device || t.key != toast.key);
                s.waiting.push(toast);
                if s.waiting.len() > MAX_WAITING {
                    s.waiting.remove(0);
                }
            });
            // It may have become known meanwhile, with nothing left to say so.
            show_waiting();
        }
        Route::AppleScript => show_with_applescript(&toast),
        Route::Nowhere => {}
    }
}

/// Asks macOS for permission, the first time it's needed.
#[allow(unsafe_code)]
fn ask_once() {
    if allowed_now() == Allowed::NotAsked {
        // SAFETY: no arguments; the native side asks once a run.
        unsafe { nl_mac_notify_request() };
    }
}

/// Shows `toast` through the centre, or replaces the one it updates
/// (`update`: quietly, straight to Notification Centre).
#[allow(unsafe_code)]
fn post(toast: &Toast, update: bool) {
    let id = identifier(&toast.device, &toast.key);
    state(|s| {
        if toast.progress.is_some() {
            if s.shown.len() >= MAX_SHOWN && !s.shown.contains_key(&id) {
                s.shown.clear();
            }
            s.shown.insert(id, toast.clone());
        } else {
            s.shown.remove(&id);
        }
    });
    let request = request_json(toast, update, &tr!("Notifications", "Reply"), &tr!("Notifications", "Send"));
    // JSON writes a NUL as an escape, so there's none inside.
    let Ok(request) = CString::new(request.to_string()) else { return };
    // SAFETY: a NUL-terminated string that outlives the call, which copies it.
    unsafe { nl_mac_notify_post(request.as_ptr()) };
}

/// The request `mac_notify.mm` makes a notification from.
fn request_json(toast: &Toast, update: bool, reply_title: &str, send: &str) -> Value {
    let ends_call = toast.actions.iter().any(|(id, _)| id == CALL_END);
    // Quiet ones go straight to Notification Centre, as on Windows; a call's
    // (ringing, or with End) still shows, without a sound.
    let quiet = toast.silent && !toast.call && !ends_call;
    let actions: Vec<Value> = toast
        .actions
        .iter()
        .filter(|(id, _)| !id.trim().is_empty())
        .take(MAX_ACTIONS)
        .map(|(id, title)| {
            let destructive = id == CALL_DECLINE || id == CALL_END;
            // A call can be answered on a locked Mac, as on a locked phone.
            // Anything else, and every reply, asks for the password first.
            let unlock = !destructive && id != CALL_ANSWER;
            json!({ "id": id, "title": title, "destructive": destructive, "unlock": unlock })
        })
        .collect();
    let reply = toast.reply.as_ref().map(|(id, placeholder)| {
        json!({ "id": id, "title": reply_title, "button": send, "placeholder": placeholder })
    });
    let category = category_id(&actions, reply.as_ref());
    let picture = toast.image.as_ref().or(toast.icon.as_ref());
    let attachment = picture.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let subtitle = if toast.attribution == APP_NAME { "" } else { toast.attribution.as_str() };
    let sound = !toast.silent && !update && (toast.call || SOUND.load(Ordering::Relaxed));
    let passive = update || quiet;
    json!({
        "id": identifier(&toast.device, &toast.key),
        "device": toast.device,
        "key": toast.key,
        "title": toast.title,
        "subtitle": subtitle,
        "body": body(toast),
        "thread": toast.device,
        "attachment": attachment,
        "sound": sound,
        "passive": passive,
        "category": category,
        "actions": actions,
        "reply": reply,
    })
}

/// The category for a set of buttons and a reply field: the same set always
/// gets the same one, across runs too.
fn category_id(actions: &[Value], reply: Option<&Value>) -> String {
    let canonical = json!([actions, reply]).to_string();
    format!("nl.{:016x}", fnv1a(canonical.as_bytes()))
}

/// 64-bit FNV-1a: small, and the same everywhere and every run.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &b| (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// The text with its progress under it.
fn body(toast: &Toast) -> String {
    let line = toast.progress.as_ref().map(progress_line).unwrap_or_default();
    match (toast.body.is_empty(), line.is_empty()) {
        (_, true) => toast.body.clone(),
        (true, false) => line,
        (false, false) => format!("{}\n{line}", toast.body),
    }
}

/// "Sending… · 12 MB of 80 MB", or the percentage when there's no label.
fn progress_line(progress: &Progress) -> String {
    let amount = if progress.label.is_empty() {
        progress.value.map(|v| format!("{}%", percent(v))).unwrap_or_default()
    } else {
        progress.label.clone()
    };
    [progress.status.as_str(), amount.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn percent(value: f64) -> u32 {
    (value.clamp(0.0, 1.0) * 100.0).round() as u32
}

/// Whether an update says something new: a notification is replaced once
/// per percent at most, not for every byte.
fn progress_changed(old: &Progress, new: &Progress) -> bool {
    old.status != new.status || old.label != new.label || old.value.map(percent) != new.value.map(percent)
}

pub fn update_progress(device: &str, key: &str, progress: Progress) {
    let id = identifier(device, key);
    let changed = state(|s| {
        if let Some(waiting) = s.waiting.iter_mut().find(|t| t.device == device && t.key == key) {
            waiting.progress = Some(progress);
            return None;
        }
        let shown = s.shown.get_mut(&id)?;
        let worth = shown.progress.as_ref().is_none_or(|old| progress_changed(old, &progress));
        shown.progress = Some(progress);
        worth.then(|| shown.clone())
    });
    if let Some(toast) = changed
        && route(allowed_now()) == Route::Centre
    {
        post(&toast, true);
    }
}

#[allow(unsafe_code)]
pub fn remove(device: &str, key: &str) {
    let id = identifier(device, key);
    state(|s| {
        s.shown.remove(&id);
        s.waiting.retain(|t| t.device != device || t.key != key);
    });
    let Ok(id) = CString::new(id) else { return };
    // SAFETY: a NUL-terminated string that outlives the call.
    unsafe { nl_mac_notify_remove(id.as_ptr()) };
}

#[allow(unsafe_code)]
pub fn remove_device(device: &str) {
    state(|s| {
        s.shown.retain(|_, t| t.device != device);
        s.waiting.retain(|t| t.device != device);
    });
    let Ok(group) = CString::new(device) else { return };
    // SAFETY: a NUL-terminated string that outlives the call.
    unsafe { nl_mac_notify_remove_group(group.as_ptr()) };
}

/// A plain notification through AppleScript: no buttons, no progress bar,
/// and it can't be taken away again.
fn show_with_applescript(toast: &Toast) {
    let script = applescript(&toast.title, &body(toast), &toast.attribution);
    let mut cmd = std::process::Command::new("osascript");
    cmd.args(["-e", &script]);
    let _ = super::spawn_and_reap(cmd);
}

fn applescript(title: &str, body: &str, subtitle: &str) -> String {
    let (title, body) = (applescript_string(title), applescript_string(body));
    if subtitle.is_empty() {
        format!("display notification {body} with title {title}")
    } else {
        let subtitle = applescript_string(subtitle);
        format!("display notification {body} with title {title} subtitle {subtitle}")
    }
}

/// `text` as an AppleScript string: only `\` and `"` need escaping, and any
/// other character, a line break too, goes in as it is.
fn applescript_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toast() -> Toast {
        Toast {
            device: "phone".into(),
            key: "0|com.whatsapp|1".into(),
            title: "Ana".into(),
            body: "Lunch?".into(),
            attribution: "WhatsApp · Pixel 9".into(),
            icon: Some(PathBuf::from("/tmp/icons/whatsapp.png")),
            image: None,
            actions: vec![("mark_read".into(), "Mark as read".into())],
            reply: Some(("r".into(), "Message Ana".into())),
            silent: false,
            progress: None,
            call: false,
            persistent: false,
        }
    }

    #[test]
    fn what_macos_allows_decides_how_it_shows() {
        assert_eq!(route(Allowed::from_code(1)), Route::Centre);
        assert_eq!(route(Allowed::from_code(-1)), Route::Wait, "still reading it at the start");
        assert_eq!(route(Allowed::from_code(0)), Route::Wait, "until macOS has been answered");
        assert_eq!(route(Allowed::from_code(3)), Route::AppleScript, "no app bundle");
        assert_eq!(route(Allowed::from_code(2)), Route::Nowhere, "the user turned them off");
        assert_eq!(Allowed::from_code(42), Allowed::Unavailable);
    }

    #[test]
    fn a_notification_carries_its_buttons_reply_picture_and_whos_it_from() {
        let request = request_json(&toast(), false, "Reply", "Send");
        assert_eq!(request["id"], identifier("phone", "0|com.whatsapp|1"));
        assert_eq!(request["device"], "phone");
        assert_eq!(request["key"], "0|com.whatsapp|1");
        assert_eq!(request["title"], "Ana");
        assert_eq!(request["subtitle"], "WhatsApp · Pixel 9");
        assert_eq!(request["body"], "Lunch?");
        assert_eq!(request["thread"], "phone");
        assert_eq!(request["attachment"], "/tmp/icons/whatsapp.png");
        assert_eq!(request["sound"], true);
        assert_eq!(request["passive"], false);
        assert_eq!(
            request["actions"],
            json!([{ "id": "mark_read", "title": "Mark as read", "destructive": false, "unlock": true }])
        );
        assert_eq!(
            request["reply"],
            json!({ "id": "r", "title": "Reply", "button": "Send", "placeholder": "Message Ana" })
        );
        assert!(request["category"].as_str().unwrap().starts_with("nl."));
    }

    #[test]
    fn a_ringing_call_has_answer_and_a_red_decline_and_rings_even_when_quiet() {
        let call = Toast {
            attribution: APP_NAME.into(),
            actions: vec![(CALL_ANSWER.into(), "Answer".into()), (CALL_DECLINE.into(), "Decline".into())],
            reply: None,
            silent: true,
            call: true,
            ..toast()
        };
        let request = request_json(&call, false, "Reply", "Send");
        assert_eq!(request["subtitle"], "", "macOS shows the app's name already");
        assert_eq!(request["passive"], false, "a call always shows");
        assert_eq!(request["sound"], false);
        assert_eq!(
            request["actions"],
            json!([
                { "id": "answer", "title": "Answer", "destructive": false, "unlock": false },
                { "id": "decline", "title": "Decline", "destructive": true, "unlock": false }
            ])
        );
        assert_eq!(request["reply"], Value::Null);
    }

    #[test]
    fn a_quiet_notification_goes_straight_to_notification_centre_unless_it_ends_a_call() {
        let quiet = Toast { silent: true, ..toast() };
        assert_eq!(request_json(&quiet, false, "Reply", "Send")["passive"], true);
        let in_call = Toast { silent: true, actions: vec![(CALL_END.into(), "End".into())], ..toast() };
        let request = request_json(&in_call, false, "Reply", "Send");
        assert_eq!(request["passive"], false);
        assert_eq!(request["actions"][0]["destructive"], true);
    }

    #[test]
    fn an_update_replaces_it_quietly() {
        let request = request_json(&toast(), true, "Reply", "Send");
        assert_eq!(request["passive"], true);
        assert_eq!(request["sound"], false);
        assert_eq!(request["id"], request_json(&toast(), false, "Reply", "Send")["id"]);
    }

    #[test]
    fn a_big_picture_wins_over_the_icon() {
        let picture = Toast { image: Some(PathBuf::from("/tmp/images/photo.jpg")), ..toast() };
        assert_eq!(request_json(&picture, false, "Reply", "Send")["attachment"], "/tmp/images/photo.jpg");
        let bare = Toast { icon: None, ..toast() };
        assert_eq!(request_json(&bare, false, "Reply", "Send")["attachment"], "");
    }

    #[test]
    fn at_most_four_buttons_and_none_without_an_id() {
        let many = Toast {
            actions: (0..7)
                .map(|i| (format!("a{i}"), format!("Action {i}")))
                .chain([(" ".into(), "Blank".into())])
                .collect(),
            ..toast()
        };
        let actions = request_json(&many, false, "Reply", "Send")["actions"].as_array().unwrap().clone();
        assert_eq!(actions.len(), MAX_ACTIONS);
        let blank_first =
            Toast { actions: vec![("".into(), "Blank".into()), ("ok".into(), "OK".into())], ..toast() };
        assert_eq!(request_json(&blank_first, false, "Reply", "Send")["actions"][0]["id"], "ok");
    }

    #[test]
    fn the_same_buttons_share_a_category_and_others_dont() {
        let a = request_json(&toast(), false, "Reply", "Send");
        let b = request_json(
            &Toast { title: "Ben".into(), key: "other".into(), ..toast() },
            false,
            "Reply",
            "Send",
        );
        assert_eq!(a["category"], b["category"]);
        let c = request_json(&Toast { reply: None, ..toast() }, false, "Reply", "Send");
        assert_ne!(a["category"], c["category"]);
        let d = request_json(&Toast { actions: Vec::new(), reply: None, ..toast() }, false, "Reply", "Send");
        assert_ne!(c["category"], d["category"]);
    }

    #[test]
    fn the_category_is_the_same_every_run() {
        // FNV-1a's published values.
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(category_id(&[], None), format!("nl.{:016x}", fnv1a(b"[[],null]")));
    }

    #[test]
    fn progress_goes_under_the_text() {
        let sending = Progress { status: "Sending…".into(), value: Some(0.42), label: String::new() };
        let with_progress = Toast { progress: Some(sending.clone()), ..toast() };
        assert_eq!(body(&with_progress), "Lunch?\nSending… · 42%");
        let alone = Toast { body: String::new(), progress: Some(sending), ..toast() };
        assert_eq!(body(&alone), "Sending… · 42%");
        let labelled =
            Progress { status: "Syncing".into(), value: Some(0.5), label: "12 MB of 80 MB".into() };
        assert_eq!(progress_line(&labelled), "Syncing · 12 MB of 80 MB");
        let unknown = Progress { status: "Waiting".into(), value: None, label: String::new() };
        assert_eq!(progress_line(&unknown), "Waiting");
        assert_eq!(
            progress_line(&Progress { status: String::new(), value: Some(1.7), label: String::new() }),
            "100%"
        );
    }

    #[test]
    fn an_update_is_shown_only_when_it_says_something_new() {
        let at = |v: f64| Progress { status: "Sending…".into(), value: Some(v), label: String::new() };
        assert!(!progress_changed(&at(0.421), &at(0.424)), "the same percent");
        assert!(progress_changed(&at(0.42), &at(0.43)));
        assert!(progress_changed(&at(0.42), &Progress { status: "Done".into(), ..at(0.42) }));
        assert!(progress_changed(&at(0.42), &Progress { label: "42 MB".into(), ..at(0.42) }));
        assert!(progress_changed(&at(0.42), &Progress { value: None, ..at(0.42) }));
    }

    #[test]
    fn what_the_user_does_comes_back_as_events() {
        let event = |kind| event_from(kind, "phone".into(), "k".into(), "r".into(), "On my way".into());
        assert_eq!(event(0), Some(ToastEvent::Opened { device: "phone".into(), key: "k".into() }));
        assert_eq!(
            event(1),
            Some(ToastEvent::Action { device: "phone".into(), key: "k".into(), action: "r".into() })
        );
        assert_eq!(
            event(2),
            Some(ToastEvent::Reply {
                device: "phone".into(),
                key: "k".into(),
                action: "r".into(),
                text: "On my way".into()
            })
        );
        assert_eq!(event(3), Some(ToastEvent::Dismissed { device: "phone".into(), key: "k".into() }));
        assert_eq!(event(9), None);
    }

    #[test]
    fn a_cleared_notification_stops_following_its_progress() {
        let progress = Progress { status: "Sending…".into(), value: Some(0.4), label: String::new() };
        let sending = Toast { progress: Some(progress), ..toast() };
        let mut state = State::default();
        let id = identifier(&sending.device, &sending.key);
        state.shown.insert(id.clone(), sending.clone());
        let (device, key) = (sending.device, sending.key);
        forget_cleared(&mut state, &ToastEvent::Opened { device: device.clone(), key: key.clone() });
        assert!(state.shown.contains_key(&id));
        forget_cleared(&mut state, &ToastEvent::Dismissed { device, key });
        assert!(state.shown.is_empty());
    }

    #[test]
    fn notifications_from_different_devices_never_share_an_identifier() {
        assert_ne!(identifier("ab", "c"), identifier("a", "bc"));
    }

    #[test]
    fn applescript_quotes_what_it_shows() {
        assert_eq!(
            applescript("Ana \"A\"", "Hi\nthere", ""),
            "display notification \"Hi\nthere\" with title \"Ana \\\"A\\\"\""
        );
        // A joined emoji, and a backslash.
        assert_eq!(applescript_string("👩\u{200d}💻 C:\\a"), "\"👩\u{200d}💻 C:\\\\a\"");
        assert_eq!(
            applescript("Ana", "Hi", "WhatsApp"),
            r#"display notification "Hi" with title "Ana" subtitle "WhatsApp""#
        );
    }

    #[test]
    fn without_an_app_bundle_everything_is_a_quiet_no_op() {
        // The tests run outside an app bundle: the centre is never touched.
        assert!(enabled());
        remove("phone", "k");
        remove_device("phone");
        update_progress(
            "phone",
            "nothing",
            Progress { status: String::new(), value: None, label: String::new() },
        );
    }
}
