// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! NectarLink's own pop-ups for phone notifications (Discussion #1732): only
//! for the apps the user picked, and for as long as they chose. Which
//! notifications pop up at all is decided in [`crate::notifications`], the
//! same way for these and the system's; one notification has one or the
//! other, never both.
//!
//! What's up is kept here, newest first. The window is
//! `OwnPopupsWindow.qml`, which counts down the time of those it shows. While
//! the PC is locked, a full-screen app is in front, or the PC's Do Not Disturb
//! is on, the pop-ups wait out of sight ([`held`]) and their time stands still.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

use nectarlink_core::DeviceId;

use crate::{
    core_host, icons,
    platform::toast::{Progress, Toast},
    state::Changes,
};

/// The most that wait at once. Older ones go; the notifications stay in the list.
const MOST: usize = 30;
/// How often it's looked at whether they may be seen, while there are any.
/// On Linux each look asks other programs.
const LOOK_EVERY: Duration = Duration::from_millis(if cfg!(target_os = "linux") { 2000 } else { 500 });

/// One pop-up.
struct Popup {
    /// Its own, never used again: a notification that turns to another chat
    /// gets a new pop-up, and an answer being written isn't for that one.
    id: u64,
    device: DeviceId,
    key: String,
    app: String,
    title: String,
    body: String,
    /// "WhatsApp · Pixel 9".
    source: String,
    icon: String,
    /// The picture's name, for `NotificationList.picture`.
    image: String,
    actions: Vec<(String, String)>,
    reply: Option<(String, String)>,
    progress: Option<Progress>,
    /// Goes up each time it has something new to say: its time starts again.
    alert: u32,
}

/// What's up, newest first.
struct Stack {
    popups: Vec<Popup>,
    last_id: u64,
    held: bool,
}

static STACK: Mutex<Stack> = Mutex::new(Stack { popups: Vec::new(), last_id: 0, held: false });
static WATCHING: AtomicBool = AtomicBool::new(false);
/// How many times the keyboard was asked to go to them (Command palette).
static ASKED: AtomicU32 = AtomicU32::new(0);

fn stack<T>(f: impl FnOnce(&mut Stack) -> T) -> T {
    f(&mut STACK.lock().unwrap_or_else(|e| e.into_inner()))
}

impl Stack {
    /// Adds `toast`'s pop-up, or changes the one its notification has where it
    /// is. `alerts`: it's news, not a silent change.
    fn show(&mut self, device: DeviceId, app: &str, toast: Toast, image: String, alerts: bool) {
        let old = self.popups.iter().position(|p| p.device == device && p.key == toast.key);
        let (id, alert) = match old {
            Some(at) => (self.popups[at].id, self.popups[at].alert + u32::from(alerts)),
            None => {
                self.last_id += 1;
                (self.last_id, 0)
            }
        };
        let popup = Popup {
            id,
            device,
            key: toast.key,
            app: app.to_owned(),
            title: toast.title,
            body: toast.body,
            source: toast.attribution,
            icon: toast.icon.map(|p| icons::file_url(&p)).unwrap_or_default(),
            image,
            actions: toast.actions,
            reply: toast.reply,
            progress: toast.progress,
            alert,
        };
        match old {
            Some(at) => self.popups[at] = popup,
            None => {
                self.popups.insert(0, popup);
                self.popups.truncate(MOST);
            }
        }
    }

    /// Takes those out that `gone` picks; whether there were any.
    fn remove(&mut self, gone: impl Fn(&Popup) -> bool) -> bool {
        let before = self.popups.len();
        self.popups.retain(|p| !gone(p));
        self.popups.len() != before
    }

    /// Takes one out for what the user did with it.
    fn take(&mut self, id: u64) -> Option<Popup> {
        let at = self.popups.iter().position(|p| p.id == id)?;
        Some(self.popups.remove(at))
    }

    fn json(&self) -> String {
        let rows = self.popups.iter().map(|p| {
            serde_json::json!({
                "id": p.id.to_string(),
                "title": p.title,
                "text": p.body,
                "source": p.source,
                "icon": p.icon,
                "image": p.image,
                "actions": p.actions.iter()
                    .map(|(id, title)| serde_json::json!({ "id": id, "title": title }))
                    .collect::<Vec<_>>(),
                "canReply": p.reply.is_some(),
                "replyLabel": p.reply.as_ref().map(|(_, label)| label.as_str()).unwrap_or_default(),
                "progress": p.progress.as_ref().map(|g| serde_json::json!({
                    "status": g.status, "value": g.value, "label": g.label,
                })),
                "alert": p.alert,
            })
        });
        serde_json::Value::Array(rows.collect()).to_string()
    }
}

/// Why this system can't have them: "" when it can, "layer" for a Wayland
/// desktop that lets no app keep a window in its place, "mac" on macOS, which
/// tells no app whether its Do Not Disturb is on.
pub fn why_not() -> &'static str {
    if cfg!(target_os = "macos") {
        return "mac";
    }
    #[cfg(target_os = "linux")]
    if crate::platform::tray::is_wayland_session() && !crate::bridge::app::layer_shell_supported() {
        return "layer";
    }
    ""
}

/// Whether they're in the top right corner of the screen, or the bottom right
/// one: where the system's own pop-ups aren't.
pub fn at_top() -> bool {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    !cfg!(target_os = "linux") || own_at_top(&desktop)
}

/// KDE and LXQt show theirs at the bottom right, GNOME at the top in the
/// middle, the others mostly at the top right.
fn own_at_top(desktop: &str) -> bool {
    desktop.split(':').any(|d| ["kde", "lxqt", "gnome"].iter().any(|n| d.eq_ignore_ascii_case(n)))
}

/// Whether `app`'s notifications have one: picked by the user, on a system that can.
pub fn wanted(app: &str) -> bool {
    core_host::host().hub.read(|s| s.own_popup_apps.contains(app)) && why_not().is_empty()
}

/// Whether this notification's pop-up is up, or waits.
pub fn has(device: DeviceId, key: &str) -> bool {
    stack(|s| s.popups.iter().any(|p| p.device == device && p.key == key))
}

pub fn any() -> bool {
    stack(|s| !s.popups.is_empty())
}

/// Whether they wait out of sight now.
pub fn held() -> bool {
    stack(|s| s.held)
}

/// What the window shows, as JSON.
pub fn json() -> String {
    stack(|s| s.json())
}

/// Shows `toast` as a pop-up of our own, with the picture `image` is the name of.
pub fn show(device: DeviceId, app: &str, toast: Toast, image: String, alerts: bool) {
    // Looked at first, outside the lock (it can take a moment), so one never
    // shows over a game for the time until the next look.
    let hold = out_of_sight();
    stack(|s| {
        s.held = hold;
        s.show(device, app, toast, image, alerts);
    });
    publish();
    if alerts && !hold {
        crate::platform::toast::play_sound();
    }
    watch();
}

pub fn remove(device: DeviceId, key: &str) {
    remove_where(|p| p.device == device && p.key == key);
}

pub fn remove_device(device: DeviceId) {
    remove_where(|p| p.device == device);
}

/// The user picked `app` out again.
pub fn remove_app(app: &str) {
    remove_where(|p| p.app == app);
}

/// Its time is up: it goes, the notification stays.
pub fn time_up(id: u64) {
    remove_where(|p| p.id == id);
}

fn remove_where(gone: impl Fn(&Popup) -> bool) {
    if stack(|s| s.remove(gone)) {
        publish();
    }
}

/// Takes a pop-up away for what the user did with it, and says which
/// notification it was and its reply action. `None`: it was gone already.
pub fn take(id: u64) -> Option<(DeviceId, String, Option<String>)> {
    let popup = stack(|s| s.take(id))?;
    publish();
    Some((popup.device, popup.key, popup.reply.map(|(action, _)| action)))
}

/// Takes all of them away; which notifications they were.
pub fn take_all() -> Vec<(DeviceId, String)> {
    let popups = stack(|s| std::mem::take(&mut s.popups));
    publish();
    popups.into_iter().map(|p| (p.device, p.key)).collect()
}

/// Moves the keyboard to them.
pub fn ask_for_keys() {
    ASKED.fetch_add(1, Ordering::Relaxed);
    publish();
}

pub fn asked() -> i32 {
    (ASKED.load(Ordering::Relaxed) & 0x7fff_ffff) as i32
}

fn publish() {
    // Tests run without a host.
    if let Some(host) = core_host::try_host() {
        host.hub.changed(Changes::OWN_POPUPS);
    }
}

/// Whether nothing may pop up on the screen now.
fn out_of_sight() -> bool {
    crate::notifications::paused()
        || crate::platform::session_locked()
        || crate::platform::quiet::full_screen()
        || crate::platform::quiet::do_not_disturb()
}

/// Keeps [`held`] right while there are pop-ups, on a thread that ends with the last.
fn watch() {
    if WATCHING.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new().name("own-popups".into()).spawn(|| {
        loop {
            std::thread::sleep(LOOK_EVERY);
            let hold = any() && out_of_sight();
            let (changed, done) = stack(|s| {
                let changed = s.held != hold;
                s.held = hold;
                let done = s.popups.is_empty();
                if done {
                    // Under the lock: one that comes now starts a thread again.
                    WATCHING.store(false, Ordering::Release);
                }
                (changed, done)
            });
            if changed {
                publish();
            }
            if done {
                return;
            }
        }
    });
    if let Err(e) = spawned {
        WATCHING.store(false, Ordering::Release);
        tracing::warn!(error = %e, "can't watch for full-screen apps");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toast(key: &str, title: &str) -> Toast {
        Toast {
            device: "d".into(),
            key: key.into(),
            title: title.into(),
            body: "Paid 12.00".into(),
            attribution: "Bank · Pixel 9".into(),
            icon: None,
            image: None,
            actions: vec![("a1".into(), "Mark as read".into())],
            reply: Some(("r1".into(), "Reply".into())),
            silent: false,
            progress: None,
            call: false,
            persistent: false,
        }
    }

    fn empty() -> Stack {
        Stack { popups: Vec::new(), last_id: 0, held: false }
    }

    fn device(n: u8) -> DeviceId {
        DeviceId([n; 32])
    }

    fn titles(s: &Stack) -> Vec<&str> {
        s.popups.iter().map(|p| p.title.as_str()).collect()
    }

    #[test]
    fn the_newest_is_first_and_a_change_stays_in_its_place() {
        let mut s = empty();
        s.show(device(1), "bank", toast("a", "one"), String::new(), true);
        s.show(device(1), "bank", toast("b", "two"), String::new(), true);
        assert_eq!(titles(&s), ["two", "one"]);
        let id = s.popups[1].id;
        s.show(device(1), "bank", toast("a", "one, again"), String::new(), true);
        assert_eq!(titles(&s), ["two", "one, again"]);
        assert_eq!((s.popups[1].id, s.popups[1].alert), (id, 1), "news: its time starts again");
        s.show(device(1), "bank", toast("a", "one, quietly"), String::new(), false);
        assert_eq!((s.popups[1].id, s.popups[1].alert), (id, 1), "a silent change doesn't");
        s.show(device(2), "bank", toast("a", "another phone"), String::new(), true);
        assert_eq!(s.popups.len(), 3, "the same key on another phone is its own");
    }

    #[test]
    fn a_pop_up_taken_down_and_shown_again_is_another_one() {
        let mut s = empty();
        s.show(device(1), "chat", toast("a", "Sam"), String::new(), true);
        let sams = s.popups[0].id;
        assert!(s.remove(|p| p.key == "a"));
        s.show(device(1), "chat", toast("a", "Alex"), String::new(), true);
        assert!(s.take(sams).is_none(), "an answer to Sam finds nobody");
        let alexs = s.popups[0].id;
        assert_eq!(s.take(alexs).unwrap().title, "Alex");
        assert!(s.popups.is_empty());
    }

    #[test]
    fn they_keep_clear_of_the_desktops_own() {
        assert!(own_at_top("KDE"));
        assert!(own_at_top("ubuntu:GNOME"));
        assert!(!own_at_top("XFCE"));
        assert!(!own_at_top("X-Cinnamon"));
        assert!(!own_at_top("sway"));
        assert!(!own_at_top(""));
    }

    #[test]
    fn only_so_many_wait_and_the_oldest_go() {
        let mut s = empty();
        for n in 0..MOST + 5 {
            s.show(device(1), "bank", toast(&n.to_string(), &n.to_string()), String::new(), true);
        }
        assert_eq!(s.popups.len(), MOST);
        assert_eq!(s.popups[0].title, (MOST + 4).to_string());
    }

    #[test]
    fn the_window_gets_what_it_shows_and_no_ids_of_phones() {
        let mut s = empty();
        let mut with_bar = toast("0|com.bank|7", "Transfer");
        with_bar.progress =
            Some(Progress { status: "Sending".into(), value: Some(0.5), label: "50%".into() });
        s.show(device(1), "bank", with_bar, "0123456789abcdef.pic".into(), true);
        let rows: serde_json::Value = serde_json::from_str(&s.json()).unwrap();
        assert_eq!(rows[0]["title"], "Transfer");
        assert_eq!(rows[0]["source"], "Bank · Pixel 9");
        assert_eq!(rows[0]["image"], "0123456789abcdef.pic");
        assert_eq!(rows[0]["actions"][0]["title"], "Mark as read");
        assert_eq!(rows[0]["canReply"], true);
        assert_eq!(rows[0]["progress"]["value"], 0.5);
        assert!(rows[0].get("key").is_none());
    }
}
