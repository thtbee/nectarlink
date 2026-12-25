// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Key mapping for touch games in the mirror window (#739): keys and mouse
//! buttons held as fingers on the phone, several at once, from a profile
//! made on the picture and saved per phone (and per app).
//!
//! Each mirror window (by its key, see [`crate::mirror::Window`]) has the
//! profile it uses and, while mapping is on, an [`engine::Engine`] that turns
//! its keys into touches. Those go out with the window's other input, to
//! phones that hold several fingers (`mirror.touch.multi`); the window
//! offers key mapping only to those (`mirroring.key_mapping`).

pub mod engine;
pub mod keys;
pub mod profile;
pub mod store;

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::Instant,
};

use nectarlink_core::MirrorInput;

use crate::mirror::{self, Phase, Window};
use engine::{Engine, Touch};
use profile::{Item, Orientation, Profile};
use store::{Saved, Settings, Store, last_key};

struct Mapped {
    window: Window,
    /// The app an app window shows (package name); none for the screen.
    app: Option<String>,
    /// The profile it uses, and its file.
    profile: Option<(String, Profile)>,
    /// While mapping is on.
    engine: Option<Engine>,
}

static WINDOWS: Mutex<Option<HashMap<String, Mapped>>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut HashMap<String, Mapped>) -> R) -> R {
    let mut guard = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(HashMap::new))
}

fn store() -> Store {
    Store::new(&crate::core_host::host().data_dir)
}

/// The settings kept beside the profiles, read once: they're asked for on the
/// window's thread, at every key the mirror takes.
static SETTINGS: Mutex<Option<Settings>> = Mutex::new(None);

fn settings() -> Settings {
    SETTINGS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(|| store().settings()).clone()
}

fn save_settings(settings: Settings) -> std::io::Result<()> {
    let saved = store().save_settings(&settings);
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(settings);
    saved
}

/// The profiles made for `old` go to `new`, the same phone paired again.
/// Whether there were any.
pub fn move_profiles(old: nectarlink_core::DeviceId, new: nectarlink_core::DeviceId) -> bool {
    let moved = store().move_phone(&old, &new).unwrap_or_else(|error| {
        tracing::warn!(%error, "can't move a phone's key mapping profiles");
        false
    });
    let mut settings = settings();
    let was = old.to_string();
    let last: Vec<_> = settings.last.keys().filter(|key| key.starts_with(&was)).cloned().collect();
    if !last.is_empty() {
        for key in last {
            if let Some(file) = settings.last.remove(&key) {
                settings.last.entry(key.replacen(&was, &new.to_string(), 1)).or_insert(file);
            }
        }
        if let Err(error) = save_settings(settings) {
            tracing::warn!(%error, "can't move the key mapping profiles last used");
        }
    }
    moved
}

/// Milliseconds since the first call: the engine's clock.
fn now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    u64::try_from(START.get_or_init(Instant::now).elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Sends a window's touches, while its picture shows.
fn send(window: Window, touches: Vec<Touch>) {
    if touches.is_empty() || !matches!(mirror::phase(&window), Some(Phase::Showing)) {
        return;
    }
    for t in touches {
        mirror::input(window, MirrorInput::Touch { action: t.action, x: t.x, y: t.y, pointer: t.pointer });
    }
}

/// The profiles a window can pick: an app window's own app's and those for
/// no app in particular; on the screen, all of the phone's.
fn choices(store: &Store, window: &Window, app: Option<&str>) -> Vec<Saved> {
    let mut all = store.list(&window.device);
    if let Some(app) = app {
        all.retain(|s| s.profile.app.as_deref().is_none_or(|a| a == app));
    }
    all
}

/// Starts looking after the window `key` (an app window of `app`, or the
/// screen), with the profile it last used, or for an app window the first
/// made for its app. Mapping starts off: typing in a game's chat would
/// otherwise be eaten.
pub fn open(key: &str, app: Option<String>) {
    let Some(window) = Window::parse(key) else { return };
    if with(|w| w.get(key).is_some_and(|m| m.app == app)) {
        return;
    }
    let store = store();
    let settings = settings();
    let options = choices(&store, &window, app.as_deref());
    let last = settings.last.get(&last_key(&window.device, app.as_deref()));
    let chosen = options
        .iter()
        .find(|s| Some(&s.file) == last)
        .or_else(|| app.as_ref().and_then(|a| options.iter().find(|s| s.profile.app.as_ref() == Some(a))))
        .map(|s| (s.file.clone(), s.profile.clone()));
    let lifted = with(|w| {
        let old = w.insert(key.to_owned(), Mapped { window, app, profile: chosen, engine: None });
        old.and_then(|m| m.engine).map(|mut e| e.lift_all()).unwrap_or_default()
    });
    send(window, lifted);
}

/// The window closed: its fingers lift and it's forgotten.
pub fn close(key: &str) {
    if let Some(mut m) = with(|w| w.remove(key)) {
        let lifted = m.engine.as_mut().map(Engine::lift_all).unwrap_or_default();
        send(m.window, lifted);
    }
}

/// Lifts every finger the window holds down (it lost the keyboard, was
/// hidden, or its picture went); mapping stays as it was.
pub fn lift(key: &str) {
    let lifted = with(|w| w.get_mut(key).and_then(|m| Some((m.window, m.engine.as_mut()?.lift_all()))));
    if let Some((window, touches)) = lifted {
        send(window, touches);
    }
}

/// Turns mapping on (with the picture `aspect` times as wide as it's tall)
/// or off. Whether it's on now: never without a profile.
pub fn set_on(key: &str, on: bool, aspect: f64) -> bool {
    let (window, lifted, now_on) = match with(|w| {
        let m = w.get_mut(key)?;
        let lifted = m.engine.take().map(|mut e| e.lift_all()).unwrap_or_default();
        if on && let Some((_, profile)) = &m.profile {
            m.engine = Some(Engine::new(profile, aspect as f32));
        }
        Some((m.window, lifted, m.engine.is_some()))
    }) {
        Some(found) => found,
        None => return false,
    };
    send(window, lifted);
    now_on
}

/// A key or button went down in the window: whether mapping took it (so it
/// isn't also sent as itself). A repeat of a held key is taken, and does
/// nothing.
pub fn key_down(key: &str, code: &str, repeat: bool) -> bool {
    let now = now_ms();
    let out = with(|w| {
        let m = w.get_mut(key)?;
        let engine = m.engine.as_mut()?;
        if !engine.maps(code) {
            return None;
        }
        Some((m.window, if repeat { Vec::new() } else { engine.key_down(code, now) }))
    });
    let Some((window, touches)) = out else { return false };
    send(window, touches);
    true
}

/// A key or button went up: whether mapping took it.
pub fn key_up(key: &str, code: &str, repeat: bool) -> bool {
    let now = now_ms();
    let out = with(|w| {
        let m = w.get_mut(key)?;
        let engine = m.engine.as_mut()?;
        if !engine.maps(code) {
            return None;
        }
        Some((m.window, if repeat { Vec::new() } else { engine.key_up(code, now) }))
    });
    let Some((window, touches)) = out else { return false };
    send(window, touches);
    true
}

/// The window's joysticks' next steps.
pub fn tick(key: &str) {
    let now = now_ms();
    let out = with(|w| w.get_mut(key).and_then(|m| Some((m.window, m.engine.as_mut()?.tick(now)))));
    if let Some((window, touches)) = out {
        send(window, touches);
    }
}

/// Whether any window's joystick is sliding (and wants [`tick`]).
pub fn moving() -> bool {
    with(|w| w.values().any(|m| m.engine.as_ref().is_some_and(Engine::moving)))
}

/// Uses the profile in `file` (of the window's phone), and remembers it.
pub fn select(key: &str, file: &str) -> bool {
    let Some((window, app)) = with(|w| w.get(key).map(|m| (m.window, m.app.clone()))) else { return false };
    let store = store();
    let Some(profile) = store.load(&window.device, file) else { return false };
    use_profile(key, window, app.as_deref(), file, profile);
    true
}

fn use_profile(key: &str, window: Window, app: Option<&str>, file: &str, profile: Profile) {
    let lifted = with(|w| {
        let m = w.get_mut(key)?;
        let lifted = m.engine.take().map(|mut e| e.lift_all());
        m.profile = Some((file.to_owned(), profile));
        lifted
    });
    send(window, lifted.unwrap_or_default());
    let mut settings = settings();
    settings.last.insert(last_key(&window.device, app), file.to_owned());
    if let Err(error) = save_settings(settings) {
        tracing::warn!(%error, "couldn't remember the key mapping profile used");
    }
}

/// Makes an empty profile called `name` for the window (for its app, in an
/// app window), for the phone's orientation now, and uses it. Its file.
pub fn create(key: &str, name: &str, landscape: bool) -> Option<String> {
    let (window, app) = with(|w| w.get(key).map(|m| (m.window, m.app.clone())))?;
    let store = store();
    let profile = Profile::new(name, app.clone(), Orientation::of(landscape));
    let profile = if profile.name.is_empty() { Profile { name: "Game".into(), ..profile } } else { profile };
    match store.create(&window.device, &profile) {
        Ok(file) => {
            use_profile(key, window, app.as_deref(), &file, profile);
            Some(file)
        }
        Err(error) => {
            tracing::warn!(%error, "couldn't save a new key mapping profile");
            None
        }
    }
}

/// Saves the editor's work over the window's profile: `json` is a profile
/// file's text. Its app stays the one it had.
pub fn save(key: &str, json: &str) -> bool {
    let Some((window, app, file, app_of_profile)) = with(|w| {
        let m = w.get(key)?;
        let (file, profile) = m.profile.as_ref()?;
        Some((m.window, m.app.clone(), file.clone(), profile.app.clone()))
    }) else {
        return false;
    };
    let edited = match Profile::parse(json.as_bytes()) {
        Ok(p) => Profile { app: app_of_profile, ..p },
        Err(error) => {
            tracing::warn!(%error, "the key mapping editor made a profile that can't be saved");
            return false;
        }
    };
    let store = store();
    if let Err(error) = store.save(&window.device, &file, &edited) {
        tracing::warn!(%error, "couldn't save a key mapping profile");
        return false;
    }
    use_profile(key, window, app.as_deref(), &file, edited);
    true
}

/// Deletes the window's profile; it then has none.
pub fn remove(key: &str) -> bool {
    let Some((window, file)) = with(|w| {
        let m = w.get(key)?;
        Some((m.window, m.profile.as_ref()?.0.clone()))
    }) else {
        return false;
    };
    if let Err(error) = store().remove(&window.device, &file) {
        tracing::warn!(%error, "couldn't delete a key mapping profile");
        return false;
    }
    let lifted = with(|w| {
        let m = w.get_mut(key)?;
        m.profile = None;
        m.engine.take().map(|mut e| e.lift_all())
    });
    send(window, lifted.unwrap_or_default());
    true
}

/// Copies a shared profile file in among the window's phone's, and uses it.
pub fn import(key: &str, path: &std::path::Path) -> bool {
    let Some((window, app)) = with(|w| w.get(key).map(|m| (m.window, m.app.clone()))) else { return false };
    let store = store();
    match store.import(&window.device, path) {
        Ok(file) => match store.load(&window.device, &file) {
            Some(profile) => {
                use_profile(key, window, app.as_deref(), &file, profile);
                true
            }
            None => false,
        },
        Err(error) => {
            tracing::info!(%error, "a key mapping file wasn't imported");
            false
        }
    }
}

/// Writes the window's profile to `path`, to share.
pub fn export(key: &str, path: &std::path::Path) -> bool {
    let Some((window, file)) = with(|w| {
        let m = w.get(key)?;
        Some((m.window, m.profile.as_ref()?.0.clone()))
    }) else {
        return false;
    };
    match store().export(&window.device, &file, path) {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(%error, "couldn't export a key mapping profile");
            false
        }
    }
}

/// The warning about online games was read: it isn't shown again.
pub fn set_warned() {
    let mut settings = settings();
    if !settings.warned {
        settings.warned = true;
        if let Err(error) = save_settings(settings) {
            tracing::warn!(%error, "couldn't remember the key mapping warning");
        }
    }
}

/// The key `code` typed `text` on this PC's keyboard: shown on that key
/// from now on, so labels match the user's key caps.
pub fn learn_key_cap(code: &str, text: &str) {
    let mut chars = text.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else { return };
    if c.is_control() || c.is_whitespace() || !keys::takes_key_cap(code) {
        return;
    }
    let cap: String = c.to_uppercase().collect();
    let mut settings = settings();
    if settings.key_caps.get(code) == Some(&cap) {
        return;
    }
    settings.key_caps.insert(code.to_owned(), cap);
    if let Err(error) = save_settings(settings) {
        tracing::debug!(%error, "couldn't remember a key cap");
    }
}

/// What the key `code` is called here: the user's key cap when it's been
/// seen, else as US keyboards print it.
pub fn label(code: &str) -> String {
    label_with(&settings().key_caps, code)
}

fn label_with(caps: &std::collections::BTreeMap<String, String>, code: &str) -> String {
    if code.is_empty() {
        return String::new();
    }
    caps.get(code).cloned().unwrap_or_else(|| keys::label(code))
}

/// The window's key mapping for QML, as JSON: `{ on, file, name, app,
/// orientation, switchKey, switchLabel, items, profiles, warned }`. Items
/// carry their keys' labels; profiles are `[{ file, name, app }]`.
pub fn state_json(key: &str) -> String {
    let Some((window, app, chosen, on)) =
        with(|w| w.get(key).map(|m| (m.window, m.app.clone(), m.profile.clone(), m.engine.is_some())))
    else {
        return "{}".to_owned();
    };
    let store = store();
    let settings = settings();
    let caps = &settings.key_caps;
    let profiles: Vec<_> = choices(&store, &window, app.as_deref())
        .into_iter()
        .map(|s| {
            serde_json::json!({ "file": s.file, "name": s.profile.name, "app": s.profile.app.unwrap_or_default() })
        })
        .collect();
    let (file, profile) = chosen.map_or((String::new(), None), |(f, p)| (f, Some(p)));
    let items: Vec<_> = profile
        .as_ref()
        .map(|p| p.items.iter().map(|item| item_json(caps, item)).collect())
        .unwrap_or_default();
    serde_json::json!({
        "on": on,
        "file": file,
        "name": profile.as_ref().map(|p| p.name.clone()).unwrap_or_default(),
        "app": app.unwrap_or_default(),
        "orientation": profile.as_ref().map(|p| p.orientation.name()).unwrap_or(""),
        "switchKey": profile.as_ref().map_or(profile::DEFAULT_SWITCH_KEY, |p| p.switch_key.as_str()),
        "switchLabel": label_with(caps, profile.as_ref().map_or(profile::DEFAULT_SWITCH_KEY, |p| p.switch_key.as_str())),
        "items": items,
        "profiles": profiles,
        "warned": settings.warned,
    })
    .to_string()
}

fn item_json(caps: &std::collections::BTreeMap<String, String>, item: &Item) -> serde_json::Value {
    match item {
        Item::Tap { key, x, y } => serde_json::json!({
            "type": "tap", "key": key, "label": label_with(caps, key), "x": x, "y": y,
        }),
        Item::Joystick { x, y, r, keys } => serde_json::json!({
            "type": "joystick", "x": x, "y": y, "r": r,
            "keys": { "up": keys.up, "left": keys.left, "down": keys.down, "right": keys.right },
            "labels": {
                "up": label_with(caps, &keys.up),
                "left": label_with(caps, &keys.left),
                "down": label_with(caps, &keys.down),
                "right": label_with(caps, &keys.right),
            },
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_follow_the_users_key_caps() {
        let mut caps = std::collections::BTreeMap::new();
        assert_eq!(label_with(&caps, "Backquote"), "`");
        caps.insert("Backquote".to_owned(), "²".to_owned());
        assert_eq!(label_with(&caps, "Backquote"), "²");
        assert_eq!(label_with(&caps, ""), "");
        assert_eq!(label_with(&caps, "Space"), "Space");
    }

    #[test]
    fn items_reach_qml_with_their_labels() {
        let caps = std::collections::BTreeMap::from([("KeyQ".to_owned(), "A".to_owned())]);
        let tap = item_json(&caps, &Item::Tap { key: "KeyQ".into(), x: 0.5, y: 0.25 });
        assert_eq!(tap["type"], "tap");
        assert_eq!(tap["label"], "A");
        let stick =
            item_json(&caps, &Item::Joystick { x: 0.2, y: 0.7, r: 0.1, keys: profile::StickKeys::default() });
        assert_eq!(stick["keys"]["up"], "KeyW");
        assert_eq!(stick["labels"]["left"], "A");
        assert!((stick["r"].as_f64().unwrap() - 0.1).abs() < 1e-6);
    }
}
