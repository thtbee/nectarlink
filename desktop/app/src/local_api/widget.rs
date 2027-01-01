// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What a desktop widget shows (API level 3): `GET /v1/widget` and
//! `POST /v1/widget`. One small answer with each device's battery and link and
//! the player the tray acts on, which can wait for a change instead of being
//! asked for over and over, and the few buttons a widget has.
//!
//! It gives nothing the rest of the API doesn't give a tool with the token: no
//! messages, calls or photos, and nothing of apps hidden on this PC. Of
//! notifications it says only whether a phone has any to clear, unless it's
//! asked for them and Notifications and messages is on, the switch the rest of
//! the API has for them. A widget is always in sight, so it then gets what the
//! phone's own lock screen shows.

use std::{
    collections::{BTreeSet, HashMap},
    sync::{Mutex, OnceLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use nectarlink_core::{DeviceId, LinkState, LockScreen, MediaAction, Notification};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    sync::{Semaphore, watch},
    time::Instant,
};

use super::{
    API_LEVEL, NoSuchDevice, Reply, feature_access, no_device, privacy, private_epoch, routes::battery_json,
    routes::button, routes::link_name, routes::not_allowed, running_slot, target_device, try_node,
    unavailable, with_state,
};
use crate::{
    media::LOCAL_DEVICE,
    state::{AppState, NotificationView, PlayerView},
};

/// How long an answer waits for a change: less than a route gets
/// (`ROUTE_TIMEOUT`), so the widget gets an answer and not an error.
const WAIT: Duration = Duration::from_secs(20);
/// How long changes gather before an answer: a song change is several in a row.
const GATHER: Duration = Duration::from_millis(100);
/// Most answers waiting at once, so they never take every connection.
const MAX_WAITING: usize = 16;
/// Most notifications of one device in an answer, and most of a text's
/// characters: a widget shows a few lines.
const NOTIFICATIONS_EACH: usize = 20;
const TEXT_CHARS: usize = 500;
/// The phone's notifications are shown here: it allows it, and so does its switch on this PC.
const SHOWS: &str = "notifications.mirror";
/// The phone takes dismissals and replies.
const ACTS: &str = "notifications.reply";

static WAITING: Semaphore = Semaphore::const_new(MAX_WAITING);

/// Counts the changes to anything a widget shows.
fn changes() -> watch::Receiver<u64> {
    static CHANGES: OnceLock<watch::Sender<u64>> = OnceLock::new();
    CHANGES
        .get_or_init(|| {
            let (changes, _) = watch::channel(0_u64);
            #[cfg(not(test))]
            {
                use crate::state::Changes;
                let shown = Changes::STATUS
                    | Changes::DEVICES
                    | Changes::DEVICE_METRICS
                    | Changes::RINGING
                    | Changes::MEDIA
                    | Changes::APPS
                    | Changes::NOTIFICATIONS
                    // Whether a phone takes replies.
                    | Changes::CAPABILITIES
                    // The API was turned off.
                    | Changes::PREFS;
                let changes = changes.clone();
                crate::core_host::host().hub.subscribe(shown, move || {
                    changes.send_modify(|n| *n = n.wrapping_add(1));
                    true
                });
            }
            changes
        })
        .subscribe()
}

/// The app a phone's player belongs to: its ID is the package name, with `#2`
/// and so on when the app has more than one.
fn player_app(id: &str) -> &str {
    id.split_once('#').map_or(id, |(app, _)| app)
}

/// Whether tools may see `player`: not when it's a phone's and its app is hidden here.
fn shown(player: &PlayerView, hidden: &BTreeSet<String>) -> bool {
    player.device == LOCAL_DEVICE || !hidden.contains(player_app(&player.player.id))
}

fn hidden_apps() -> BTreeSet<String> {
    with_state(AppState::hidden_apps).unwrap_or_default()
}

/// The player the tray acts on, of the ones tools may see.
#[cfg(not(test))]
fn current_player() -> Option<PlayerView> {
    let hidden = hidden_apps();
    crate::media::current_player_of(|p| shown(p, &hidden))
}

#[cfg(test)]
fn current_player() -> Option<PlayerView> {
    None
}

/// The players tools may see.
fn players() -> Vec<PlayerView> {
    let hidden = hidden_apps();
    let phones = with_state(|s| s.media.clone()).unwrap_or_default();
    phones.into_iter().chain(crate::media::local_views()).filter(|p| shown(p, &hidden)).collect()
}

fn unix_ms(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Where a player is, in a way that stays the same while it only plays on.
#[derive(Debug, Clone, PartialEq)]
struct Place {
    device: DeviceId,
    player: String,
    playing: bool,
    /// When what plays was at its start, in Unix milliseconds. Paused, the position itself.
    at: i64,
}

/// Players tell their position a little early or late: only more than this is a jump.
const JUMP_MS: u64 = 2_000;

impl Place {
    fn of(view: &PlayerView) -> Option<Place> {
        let position = i64::try_from(view.player.position?).ok()?;
        let playing = view.player.playing;
        let at = if playing { unix_ms(view.at) as i64 - position } else { position };
        Some(Place { device: view.device, player: view.player.id.clone(), playing, at })
    }

    /// Notes where the player is `now` in `kept`, unless it's still where that says, and
    /// gives what's there then.
    fn keep(kept: &mut Option<Place>, now: Option<Place>) -> Option<i64> {
        let same = matches!((&*kept, &now), (Some(kept), Some(now))
            if kept.at.abs_diff(now.at) <= JUMP_MS && Place { at: kept.at, ..now.clone() } == *kept);
        if !same {
            *kept = now;
        }
        kept.as_ref().map(|place| place.at)
    }
}

/// What a widget shows.
struct Snapshot {
    ready: bool,
    devices: Value,
    media: Value,
    /// Where the player is, apart: it moves on by itself, which is no change.
    position: Value,
    /// A jump to somewhere else is one ([`Place`]).
    place: Option<i64>,
    /// `None` when they weren't asked for, `null` when they aren't allowed.
    notifications: Option<Value>,
}

impl Snapshot {
    /// `kept`: where the player was the last time.
    fn new(ready: bool, devices: Value, player: Option<&PlayerView>, kept: &mut Option<Place>) -> Snapshot {
        let text = |value: &Option<String>| {
            value.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned)
        };
        let media = player.map_or(Value::Null, |view| {
            let player = &view.player;
            json!({
                // `null` is this PC.
                "device": (view.device != LOCAL_DEVICE).then(|| view.device.to_string()),
                "player": player.id,
                "app": player.app,
                "title": text(&player.title),
                "artist": text(&player.artist),
                "playing": player.playing,
                "durationMs": player.duration,
                "actions": player.actions,
                "artPath": view.art,
            })
        });
        let position = player.map_or(Value::Null, |view| {
            json!({
                "positionMs": view.player.position,
                "positionAt": unix_ms(view.at),
            })
        });
        let place = Place::keep(kept, player.and_then(Place::of));
        Snapshot { ready, devices, media, position, place, notifications: None }
    }

    /// Changes when something shown does.
    fn revision(&self) -> String {
        let shown = json!([self.ready, self.devices, self.media, self.place, self.notifications]).to_string();
        blake3::hash(shown.as_bytes()).to_hex()[..16].to_owned()
    }

    fn reply(mut self) -> Reply {
        let revision = self.revision();
        if let (Some(media), Value::Object(position)) = (self.media.as_object_mut(), self.position) {
            media.extend(position);
        }
        let mut body = json!({
            "ok": true,
            "api": API_LEVEL,
            "revision": revision,
            "devicesReady": self.ready,
            "devices": self.devices,
            "media": self.media,
        });
        if let Some(notifications) = self.notifications {
            body["notifications"] = notifications;
        }
        (200, "OK", body)
    }
}

fn devices_json(s: &AppState) -> Value {
    s.devices
        .iter()
        .map(|d| {
            let (online, link) = link_name(&d.link);
            let id = d.id.to_string();
            json!({
                "name": crate::settings::nickname_for(&id).unwrap_or_else(|| d.info.name.clone()),
                "id": id,
                "platform": d.info.os,
                "kind": d.info.kind,
                "online": online,
                "link": link,
                // Unix seconds, while it's offline.
                "lastSeen": match d.link {
                    LinkState::Offline { last_seen } => last_seen,
                    _ => None,
                },
                "battery": d.battery.as_ref().map(battery_json),
                "ringing": s.ringing_devices.contains(&d.id),
                "clearable": online && s.dismissible(Some(d.id)).next().is_some(),
            })
        })
        .collect()
}

/// The notifications a widget shows, newest first: of connected phones, those that made a
/// sound or popped up there, without the ones its lock screen keeps to itself. Only of phones
/// with Notifications on for this PC.
fn for_widget(s: &AppState) -> Vec<&NotificationView> {
    let mut found: Vec<_> = s
        .notifications
        .iter()
        .filter(|n| {
            s.has_alerted(n)
                && n.notification.lock_screen != LockScreen::Secret
                && privacy::visible(s, &n.notification.app)
                && feature_access(s, n.device, SHOWS) == Some(true)
        })
        .collect();
    found.sort_by_key(|n| std::cmp::Reverse(n.notification.when));
    let mut of_device = HashMap::<DeviceId, usize>::new();
    found.retain(|n| {
        let count = of_device.entry(n.device).or_default();
        *count += 1;
        *count <= NOTIFICATIONS_EACH
    });
    found
}

/// The start of a long text.
fn cut(text: &Option<String>) -> Option<String> {
    text.as_ref().map(|text| text.chars().take(TEXT_CHARS).collect())
}

fn notifications_json(s: &AppState) -> Value {
    for_widget(s)
        .into_iter()
        .map(|view| {
            let n = &view.notification;
            let acts = feature_access(s, view.device, ACTS) == Some(true);
            let hidden = n.lock_screen != LockScreen::Shown;
            json!({
                "deviceId": view.device.to_string(),
                "key": n.key,
                "app": n.app,
                "appScope": privacy::app_scope(&n.app),
                "appName": n.app_name,
                "iconPath": s.app_icons.get(&n.app).map(|p| p.to_string_lossy()),
                // Without title and text: the phone's lock screen leaves them out.
                "contentHidden": hidden,
                "title": if hidden { None } else { cut(&n.title) },
                "text": if hidden { None } else { cut(&n.text) },
                "timestampMs": n.when,
                "dismissible": acts && !n.ongoing,
                // It's written in NectarLink's own window, which shows all of it.
                "replies": acts && takes_reply(n),
            })
        })
        .collect()
}

/// They're read only while the API may give notifications, all through.
fn read_notifications() -> Value {
    let Some(epoch) = private_epoch() else { return Value::Null };
    let read = with_state(notifications_json).unwrap_or_else(|| json!([]));
    if private_epoch() == Some(epoch) { read } else { Value::Null }
}

fn snapshot(notifications: bool) -> Snapshot {
    static KEPT: Mutex<Option<Place>> = Mutex::new(None);
    let (ready, devices) =
        with_state(|s| (matches!(s.status, Some(crate::state::CoreStatus::Ready { .. })), devices_json(s)))
            .unwrap_or_else(|| (false, json!([])));
    let player = current_player();
    let mut now =
        Snapshot::new(ready, devices, player.as_ref(), &mut KEPT.lock().unwrap_or_else(|e| e.into_inner()));
    now.notifications = notifications.then(read_notifications);
    now
}

/// `GET /v1/widget`. With `?since=` a revision, it answers once something
/// changed since, or as it is after [`WAIT`]. `?notifications=1` has them too.
pub(super) async fn read(query: &HashMap<String, String>) -> Reply {
    let notifications = query.get("notifications").is_some_and(|v| v == "1");
    let snapshot = || snapshot(notifications);
    let Some(since) = query.get("since").filter(|s| !s.is_empty()) else { return snapshot().reply() };
    let Ok(_waiting) = WAITING.try_acquire() else {
        return (503, "Service Unavailable", json!({ "ok": false, "error": "too_many_requests" }));
    };
    // Turning the API off, or on again on another port, ends the wait.
    let run = || running_slot().lock().unwrap_or_else(|e| e.into_inner()).generation();
    let started = run();
    wait_for_change(since, changes(), snapshot, || run() == started)
        .await
        .map_or_else(unavailable, Snapshot::reply)
}

/// The first snapshot that isn't `since`, or the one there is after [`WAIT`].
/// `None` when the API was turned off meanwhile (`on`).
async fn wait_for_change(
    since: &str,
    mut changes: watch::Receiver<u64>,
    read: impl Fn() -> Snapshot,
    on: impl Fn() -> bool,
) -> Option<Snapshot> {
    let end = Instant::now() + WAIT;
    loop {
        // Seen before it's read: a change while it's read is looked at next.
        changes.borrow_and_update();
        let now = read();
        if !on() {
            return None;
        }
        if now.revision() != since || Instant::now() >= end {
            return Some(now);
        }
        match tokio::time::timeout_at(end, changes.changed()).await {
            Ok(Ok(())) => tokio::time::sleep(GATHER).await,
            Ok(Err(_)) => tokio::time::sleep_until(end).await,
            Err(_) => {}
        }
    }
}

#[derive(Debug, Deserialize)]
struct Press {
    action: String,
    /// A device as in the other routes. For a player, the one it's on, and
    /// none for this PC's.
    #[serde(default)]
    device: Option<String>,
    #[serde(default)]
    player: Option<String>,
    /// The notification a button is for.
    #[serde(default)]
    key: Option<String>,
}

fn accepted() -> Reply {
    (200, "OK", json!({ "ok": true, "accepted": true }))
}

/// `POST /v1/widget`: one of a widget's buttons.
pub(super) async fn press(body: &[u8]) -> Reply {
    let Ok(press) = serde_json::from_slice::<Press>(body) else {
        return (400, "Bad Request", json!({ "ok": false, "error": "invalid_json" }));
    };
    let device = press.device.as_deref();
    match press.action.as_str() {
        "ring" | "stop_ring" => ring(device, press.action == "ring").await,
        "send_clipboard" => send_clipboard(device).await,
        "clear_notifications" => clear_notifications(device).await,
        "dismiss" => dismiss(device, press.key.as_deref()).await,
        "reply" => open_reply(device, press.key.as_deref()),
        "open" => {
            #[cfg(not(test))]
            crate::bridge::app::request_activation();
            accepted()
        }
        // To a position isn't a button.
        action => match MediaAction::parse(action).filter(|a| *a != MediaAction::Seek) {
            Some(action) => press_media(device, press.player.as_deref(), action).await,
            None => (400, "Bad Request", json!({ "ok": false, "error": "invalid_action" })),
        },
    }
}

/// The device a button is for.
fn pressed_device(requested: Option<&str>) -> Result<DeviceId, Reply> {
    match target_device(requested) {
        Ok(Some(device)) => Ok(device),
        Ok(None) | Err(NoSuchDevice) => Err(no_device()),
    }
}

async fn ring(device: Option<&str>, on: bool) -> Reply {
    let device = match pressed_device(device) {
        Ok(device) => device,
        Err(refused) => return refused,
    };
    let Some(node) = try_node() else { return unavailable() };
    super::routes::ring(&node, device, on).await.map_or_else(|refused| refused, |()| accepted())
}

/// As the app's own Send clipboard: it says how it went, and what's marked
/// private or comes from an excluded app stays here.
async fn send_clipboard(device: Option<&str>) -> Reply {
    let device = match pressed_device(device) {
        Ok(device) => device,
        Err(refused) => return refused,
    };
    if try_node().is_none() {
        return unavailable();
    }
    if let Err(refused) = button("clipboard.send", json!({ "device": device.to_string() })).await {
        return refused;
    }
    // Reading a copied picture takes a moment.
    tokio::task::spawn_blocking(move || crate::clipboard::send_now(device));
    accepted()
}

/// As the app's own Clear all, on the phone too. Only for a phone that was named: the
/// first one there is may not be the one that was meant, and the phone can't undo it.
async fn clear_notifications(device: Option<&str>) -> Reply {
    let Some(named) = device.filter(|d| !d.trim().is_empty()) else { return no_device() };
    let device = match pressed_device(Some(named)) {
        Ok(device) => device,
        Err(refused) => return refused,
    };
    let online = with_state(|s| {
        s.devices.iter().any(|d| d.id == device && matches!(d.link, LinkState::Online { .. }))
    });
    if online != Some(true) || try_node().is_none() {
        return unavailable();
    }
    if let Err(refused) = button("notification.dismiss_all", json!({ "device": device.to_string() })).await {
        return refused;
    }
    // Taking many pop-ups down takes a moment.
    tokio::task::spawn_blocking(move || crate::notifications::dismiss_all(Some(device)));
    accepted()
}

/// The notification under `key`, of those the widget shows.
fn shown_notification<'a>(s: &'a AppState, device: DeviceId, key: &str) -> Result<&'a Notification, Reply> {
    for_widget(s)
        .into_iter()
        .find(|n| n.device == device && n.notification.key == key)
        .map(|n| &n.notification)
        .ok_or_else(no_notification)
}

fn no_notification() -> Reply {
    (404, "Not Found", json!({ "ok": false, "error": "no_notification" }))
}

fn invalid_action() -> Reply {
    (400, "Bad Request", json!({ "ok": false, "error": "invalid_action" }))
}

/// The phone a notification's button is for: named, as for clearing them all.
fn named_device(device: Option<&str>) -> Result<DeviceId, Reply> {
    pressed_device(Some(device.filter(|d| !d.trim().is_empty()).ok_or_else(no_device)?))
}

/// Checks a button for a notification: allowed at all, the phone named, the notification one
/// the widget shows, and `can` it.
fn for_notification(
    device: Option<&str>,
    key: Option<&str>,
    can: impl FnOnce(&Notification) -> bool,
) -> Result<(DeviceId, String), Reply> {
    if private_epoch().is_none() {
        return Err(not_allowed());
    }
    let key = key.filter(|k| !k.is_empty()).ok_or_else(invalid_action)?;
    let device = named_device(device)?;
    with_state(|s| check_notification(s, device, key, can)).unwrap_or_else(|| Err(unavailable()))?;
    if try_node().is_none() {
        return Err(unavailable());
    }
    Ok((device, key.to_owned()))
}

fn check_notification(
    s: &AppState,
    device: DeviceId,
    key: &str,
    can: impl FnOnce(&Notification) -> bool,
) -> Result<(), Reply> {
    let n = shown_notification(s, device, key)?;
    let can = feature_access(s, device, ACTS) == Some(true) && can(n);
    if can { Ok(()) } else { Err(unavailable()) }
}

/// As the app's own dismiss, on the phone too, with Undo in the app for a moment.
async fn dismiss(device: Option<&str>, key: Option<&str>) -> Reply {
    let (device, key) = match for_notification(device, key, |n| !n.ongoing) {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    // Not the agents' `notification.dismiss`, which asks: this is the widget's own button.
    if let Err(refused) = button("notification.dismiss_one", json!({ "device": device.to_string() })).await {
        return refused;
    }
    tokio::task::spawn_blocking(move || crate::notifications::dismiss_with_undo(device, key));
    accepted()
}

fn takes_reply(n: &Notification) -> bool {
    n.actions.iter().any(|a| a.reply)
}

/// Opens the notification in NectarLink with its reply field ready. Nothing is sent from
/// here: the user writes and sends it there.
fn open_reply(device: Option<&str>, key: Option<&str>) -> Reply {
    match for_notification(device, key, takes_reply) {
        Ok((device, key)) => {
            crate::bridge::app::ask_for_reply(device, key);
            accepted()
        }
        Err(refused) => refused,
    }
}

/// A button for a player. It names the player it was drawn for: another one
/// may have taken over since.
async fn press_media(device: Option<&str>, player: Option<&str>, action: MediaAction) -> Reply {
    let Some(player) = player.filter(|p| !p.is_empty()) else {
        return (400, "Bad Request", json!({ "ok": false, "error": "invalid_action" }));
    };
    let device = match device {
        None => LOCAL_DEVICE,
        Some(device) => match pressed_device(Some(device)) {
            Ok(device) => device,
            Err(refused) => return refused,
        },
    };
    if let Err(refused) = can_press(&players(), device, player, action) {
        return refused;
    }
    let mut args = json!({ "action": action.as_str() });
    if device != LOCAL_DEVICE {
        args["device"] = json!(device.to_string());
    }
    if let Err(refused) = button("media.button", args).await {
        return refused;
    }
    crate::media::command(device, player.to_owned(), action, None);
    accepted()
}

/// Whether `player` is still there and takes `action`.
fn can_press(
    players: &[PlayerView],
    device: DeviceId,
    player: &str,
    action: MediaAction,
) -> Result<(), Reply> {
    let Some(view) = players.iter().find(|p| p.device == device && p.player.id == player) else {
        return Err((404, "Not Found", json!({ "ok": false, "error": "no_player" })));
    };
    if !view.player.actions.iter().any(|a| a == action.as_str()) {
        return Err(unavailable());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nectarlink_core::MediaPlayer;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn player(device: DeviceId, id: &str, title: &str) -> PlayerView {
        PlayerView {
            device,
            player: MediaPlayer {
                id: id.into(),
                app: "Player".into(),
                title: Some(title.into()),
                artist: Some("  ".into()),
                album: None,
                playing: true,
                duration: Some(180_000),
                position: Some(1_000),
                actions: vec!["pause".into(), "next".into()],
                art_key: None,
                art: None,
            },
            art: None,
            at: UNIX_EPOCH + Duration::from_secs(10),
        }
    }

    fn with_title(title: &str) -> Snapshot {
        Snapshot::new(true, json!([]), Some(&player(LOCAL_DEVICE, "music", title)), &mut None)
    }

    #[test]
    fn the_revision_changes_with_what_is_shown_and_not_with_the_position() {
        let mut later = player(LOCAL_DEVICE, "music", "One");
        later.player.position = Some(90_000);
        later.at += Duration::from_secs(89);
        let later = Snapshot::new(true, json!([]), Some(&later), &mut None);
        assert_eq!(later.revision(), with_title("One").revision());
        assert_ne!(later.revision(), with_title("Two").revision());
        assert_ne!(later.revision(), Snapshot::new(true, json!([]), None, &mut None).revision());

        let body = later.reply().2;
        assert_eq!(body["media"]["positionMs"], 90_000);
        assert_eq!(body["media"]["positionAt"], 99_000);
        assert_eq!(body["media"]["device"], Value::Null, "this PC");
        assert_eq!(body["media"]["artist"], Value::Null, "blank");
        assert!(Snapshot::new(true, json!([]), None, &mut None).reply().2["media"].is_null());
    }

    #[test]
    fn a_jump_to_another_position_is_a_change() {
        let mut kept = None;
        let mut now = player(LOCAL_DEVICE, "music", "One");
        let mut revision = |now: &PlayerView| Snapshot::new(true, json!([]), Some(now), &mut kept).revision();
        let before = revision(&now);
        // It plays on, and tells its position now and then, never quite exactly.
        for off in [900, 0, 1_800, 200] {
            now.at += Duration::from_secs(10);
            now.player.position = Some(unix_ms(now.at) - 9_000 + off);
            assert_eq!(revision(&now), before, "{off}");
        }
        now.player.position = Some(170_000);
        let jumped = revision(&now);
        assert_ne!(jumped, before);
        assert_eq!(revision(&now), jumped);

        // Paused, it stays where it is, however long that is, until someone moves it.
        now.player.playing = false;
        let paused = revision(&now);
        assert_ne!(paused, jumped);
        now.at += Duration::from_secs(60);
        assert_eq!(revision(&now), paused);
        now.player.position = Some(20_000);
        assert_ne!(revision(&now), paused);
    }

    #[test]
    fn a_device_shows_its_link_battery_and_when_it_was_seen() {
        use nectarlink_core::{Battery, ConnectionPath, DeviceInfo, DeviceKind, NodeEvent, PairedDevice};
        let id = DeviceId([1; 32]);
        let mut s = AppState::default();
        s.apply(&NodeEvent::DeviceAdded(PairedDevice {
            id,
            info: DeviceInfo {
                name: "Phone".into(),
                kind: DeviceKind::Phone,
                os: "android".into(),
                os_ver: "16".into(),
                model: None,
                accent: None,
                screen: None,
                install_id: None,
                app: None,
            },
            paired_at: 1,
            link: LinkState::Offline { last_seen: Some(1_730_000_000) },
            can_wake: false,
            reconnect: true,
            removed_by_peer: false,
            bluetooth_only: false,
            bluetooth_only_there: false,
            can_be_bluetooth_only: false,
            sleeps: false,
            asleep: false,
            too_old: false,
        }));
        let offline = devices_json(&s);
        assert_eq!(
            offline[0],
            json!({
                "id": id.to_string(),
                "name": "Phone",
                "platform": "android",
                "kind": "phone",
                "online": false,
                "link": "offline",
                "lastSeen": 1_730_000_000,
                "battery": null,
                "ringing": false,
                "clearable": false,
            })
        );

        let link = |rtt_ms| LinkState::Online { path: ConnectionPath::Lan, rtt_ms };
        s.apply(&NodeEvent::LinkChanged { device: id, link: link(4) });
        s.apply(&NodeEvent::Battery {
            device: id,
            battery: Battery {
                level: 84,
                charging: false,
                full_in: None,
                plugged: None,
                cell_bars: None,
                cell_type: None,
                wifi_bars: None,
                unplug_at: None,
                plug_in_at: None,
                saver: false,
            },
        });
        let online = devices_json(&s);
        assert_eq!(online[0]["online"], true);
        assert_eq!(online[0]["link"], "lan");
        assert_eq!(online[0]["lastSeen"], Value::Null);
        assert_eq!(online[0]["battery"]["level"], 84);

        // The round trip isn't shown, so it's no change.
        s.apply(&NodeEvent::LinkChanged { device: id, link: link(90) });
        assert_eq!(devices_json(&s), online);

        // One that stays up can't be cleared; one that doesn't can, while the phone is there.
        let notification = |key: &str, ongoing: bool| nectarlink_core::Notification {
            key: key.into(),
            app: "org.example.chat".into(),
            app_name: "Chat".into(),
            title: Some("Private title".into()),
            text: None,
            sub: None,
            when: 100,
            actions: Vec::new(),
            silent: false,
            ongoing,
            sounded: false,
            lock_screen: Default::default(),
            icon: None,
            image: None,
            live: None,
            conversation: None,
        };
        s.apply(&NodeEvent::NotificationPosted { device: id, notification: notification("music", true) });
        assert_eq!(devices_json(&s)[0]["clearable"], false);
        s.apply(&NodeEvent::NotificationPosted { device: id, notification: notification("chat", false) });
        let some = devices_json(&s);
        assert_eq!(some[0]["clearable"], true);
        assert!(!some.to_string().contains("Private title"), "nothing of what they say");
        s.apply(&NodeEvent::LinkChanged { device: id, link: LinkState::Offline { last_seen: None } });
        assert_eq!(devices_json(&s)[0]["clearable"], false);
    }

    /// A phone that's connected and takes replies.
    fn with_phone(id: DeviceId) -> AppState {
        use nectarlink_core::{
            CapabilityMatrix, ConnectionPath, DeviceInfo, DeviceKind, FeatureState, NodeEvent, PairedDevice,
        };
        let mut s = AppState::default();
        s.apply(&NodeEvent::DeviceAdded(PairedDevice {
            id,
            info: DeviceInfo {
                name: "Phone".into(),
                kind: DeviceKind::Phone,
                os: "android".into(),
                os_ver: "16".into(),
                model: None,
                accent: None,
                screen: None,
                install_id: None,
                app: None,
            },
            paired_at: 1,
            link: LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 4 },
            can_wake: false,
            reconnect: true,
            removed_by_peer: false,
            bluetooth_only: false,
            bluetooth_only_there: false,
            can_be_bluetooth_only: false,
            sleeps: false,
            asleep: false,
            too_old: false,
        }));
        let features = [SHOWS, ACTS].map(|id| (id, FeatureState::Available)).into_iter().collect();
        s.matrices.insert(id, CapabilityMatrix { device: id, features });
        s
    }

    fn message(key: &str, when: i64) -> Notification {
        Notification {
            key: key.into(),
            app: "org.example.chat".into(),
            app_name: "Chat".into(),
            title: Some("Sam".into()),
            text: Some("Lunch?".into()),
            sub: None,
            when,
            actions: vec![nectarlink_core::NotificationAction {
                id: "2:reply".into(),
                title: "Reply".into(),
                reply: true,
            }],
            silent: false,
            ongoing: false,
            sounded: false,
            lock_screen: LockScreen::Shown,
            icon: None,
            image: None,
            live: None,
            conversation: None,
        }
    }

    fn post(s: &mut AppState, device: DeviceId, notification: Notification) {
        s.apply(&nectarlink_core::NodeEvent::NotificationPosted { device, notification });
    }

    fn keys(s: &AppState) -> Vec<String> {
        for_widget(s).iter().map(|n| n.notification.key.clone()).collect()
    }

    #[test]
    fn a_widget_shows_what_made_a_sound_newest_first() {
        use crate::state::AppRule;
        let phone = DeviceId([1; 32]);
        let mut s = with_phone(phone);
        post(&mut s, phone, message("old", 10));
        post(&mut s, phone, message("new", 30));
        post(&mut s, phone, Notification { silent: true, ..message("quiet", 20) });
        assert_eq!(keys(&s), ["new", "old"]);
        // Posted again without a sound, it's still the message that made one.
        post(&mut s, phone, Notification { silent: true, text: Some("Hello?".into()), ..message("old", 40) });
        assert_eq!(keys(&s), ["old", "new"]);
        // Gone and back without a sound, it isn't.
        s.apply(&nectarlink_core::NodeEvent::NotificationRemoved { device: phone, key: "old".into() });
        post(&mut s, phone, Notification { silent: true, ..message("old", 50) });
        assert_eq!(keys(&s), ["new"]);
        // Nothing of a hidden app, nor of a phone that's away.
        s.set_app_rule("org.example.chat", AppRule::Hidden);
        assert!(keys(&s).is_empty());
        s.set_app_rule("org.example.chat", AppRule::Show);
        assert_eq!(keys(&s), ["new"]);
        s.apply(&nectarlink_core::NodeEvent::LinkChanged {
            device: phone,
            link: LinkState::Offline { last_seen: None },
        });
        assert!(keys(&s).is_empty());
    }

    #[test]
    fn a_widget_shows_what_the_phones_lock_screen_would() {
        let phone = DeviceId([1; 32]);
        let mut s = with_phone(phone);
        post(&mut s, phone, message("shown", 30));
        post(&mut s, phone, Notification { lock_screen: LockScreen::Private, ..message("private", 20) });
        post(&mut s, phone, Notification { lock_screen: LockScreen::Secret, ..message("secret", 10) });
        let shown = notifications_json(&s);
        assert_eq!(shown.as_array().unwrap().len(), 2);
        assert_eq!(shown[0]["title"], "Sam");
        assert_eq!(shown[0]["text"], "Lunch?");
        assert_eq!(shown[0]["contentHidden"], false);
        assert_eq!(shown[0]["dismissible"], true);
        assert_eq!(shown[0]["replies"], true);
        assert_eq!(shown[1]["appName"], "Chat");
        assert_eq!(shown[1]["contentHidden"], true);
        // NectarLink's own window shows it all, so it can be answered there.
        assert_eq!(shown[1]["replies"], true);
        for nothing in ["title", "text"] {
            assert_eq!(shown[1][nothing], Value::Null, "{nothing}");
        }
        assert!(check_notification(&s, phone, "private", takes_reply).is_ok());
        assert_eq!(check_notification(&s, phone, "secret", takes_reply).unwrap_err().0, 404);
    }

    #[test]
    fn a_button_is_only_for_a_notification_the_widget_shows() {
        let phone = DeviceId([1; 32]);
        let mut s = with_phone(phone);
        post(&mut s, phone, message("chat", 10));
        post(&mut s, phone, Notification { actions: Vec::new(), ..message("news", 20) });
        assert!(check_notification(&s, phone, "chat", takes_reply).is_ok());
        assert_eq!(check_notification(&s, phone, "news", takes_reply).unwrap_err().2["error"], "unavailable");
        assert!(check_notification(&s, phone, "news", |n| !n.ongoing).is_ok());
        let gone = check_notification(&s, phone, "gone", takes_reply).unwrap_err();
        assert_eq!((gone.0, &gone.2["error"]), (404, &json!("no_notification")));
        assert_eq!(check_notification(&s, DeviceId([2; 32]), "chat", takes_reply).unwrap_err().0, 404);
        // A phone that takes neither.
        let matrix = s.matrices.get_mut(&phone).unwrap();
        matrix.features.remove(ACTS);
        assert_eq!(notifications_json(&s)[0]["replies"], false);
        assert_eq!(notifications_json(&s)[1]["dismissible"], false);
        assert_eq!(check_notification(&s, phone, "chat", takes_reply).unwrap_err().2["error"], "unavailable");
        // Notifications turned off for the phone: nothing of it.
        s.matrices.get_mut(&phone).unwrap().features.remove(SHOWS);
        assert_eq!(notifications_json(&s), json!([]));
        assert_eq!(check_notification(&s, phone, "chat", takes_reply).unwrap_err().0, 404);
    }

    #[test]
    fn a_new_notification_is_a_change_and_a_long_text_is_cut() {
        let phone = DeviceId([1; 32]);
        let mut s = with_phone(phone);
        let revision = |s: &AppState| {
            let mut now = Snapshot::new(true, json!([]), None, &mut None);
            now.notifications = Some(notifications_json(s));
            now.revision()
        };
        let before = revision(&s);
        post(&mut s, phone, Notification { text: Some("é".repeat(4_000)), ..message("a", 1) });
        assert_ne!(revision(&s), before);
        assert_eq!(notifications_json(&s)[0]["text"].as_str().unwrap().chars().count(), TEXT_CHARS);
        for n in 2..60 {
            post(&mut s, phone, message(&n.to_string(), n));
        }
        assert_eq!(notifications_json(&s).as_array().unwrap().len(), NOTIFICATIONS_EACH);
        assert_eq!(notifications_json(&s)[0]["timestampMs"], 59);
    }

    #[test]
    fn players_of_hidden_apps_stay_out() {
        let phone = DeviceId([1; 32]);
        let hidden = BTreeSet::from(["org.example.music".to_owned()]);
        assert!(!shown(&player(phone, "org.example.music", "One"), &hidden));
        assert!(!shown(&player(phone, "org.example.music#2", "One"), &hidden));
        assert!(shown(&player(phone, "org.example.musical", "One"), &hidden));
        // Rules are for phone apps, not this PC's.
        assert!(shown(&player(LOCAL_DEVICE, "org.example.music", "One"), &hidden));
    }

    #[test]
    fn a_media_button_only_reaches_the_player_it_was_drawn_for() {
        let phone = DeviceId([1; 32]);
        let players = [player(phone, "music", "One"), player(LOCAL_DEVICE, "browser", "Two")];
        assert!(can_press(&players, phone, "music", MediaAction::Pause).is_ok());
        assert_eq!(can_press(&players, LOCAL_DEVICE, "music", MediaAction::Pause).unwrap_err().0, 404);
        assert_eq!(
            can_press(&players, phone, "gone", MediaAction::Next).unwrap_err().2["error"],
            "no_player"
        );
        assert_eq!(can_press(&players, phone, "music", MediaAction::Previous).unwrap_err().0, 409);
    }

    #[tokio::test]
    async fn buttons_are_checked_before_anything_happens() {
        for (body, status, error) in [
            ("{", 400, "invalid_json"),
            (r#"{"device":"Pixel"}"#, 400, "invalid_json"),
            (r#"{"action":"unpair"}"#, 400, "invalid_action"),
            (r#"{"action":"seek","player":"music"}"#, 400, "invalid_action"),
            (r#"{"action":"pause"}"#, 400, "invalid_action"),
            (r#"{"action":"pause","player":"music","device":"not-a-phone"}"#, 409, "no_device"),
            (r#"{"action":"ring","device":"not-a-phone"}"#, 409, "no_device"),
            (r#"{"action":"stop_ring"}"#, 409, "no_device"),
            (r#"{"action":"send_clipboard"}"#, 409, "no_device"),
            (r#"{"action":"clear_notifications"}"#, 409, "no_device"),
            (r#"{"action":"clear_notifications","device":" "}"#, 409, "no_device"),
            (r#"{"action":"clear_notifications","device":"not-a-phone"}"#, 409, "no_device"),
        ] {
            let (code, _, answer) = press(body.as_bytes()).await;
            assert_eq!((code, answer["error"].as_str()), (status, Some(error)), "{body}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_old_revision_is_answered_at_once_and_the_current_one_waits() {
        let (_changes, changed) = watch::channel(0);
        let before = Instant::now();
        let now = wait_for_change("old", changed.clone(), || with_title("One"), || true).await.unwrap();
        assert_eq!(before.elapsed(), Duration::ZERO);

        // Nothing changes: the same again after the wait.
        let same = wait_for_change(&now.revision(), changed, || with_title("One"), || true).await.unwrap();
        assert_eq!(same.revision(), now.revision());
        assert_eq!(before.elapsed(), WAIT);
    }

    #[tokio::test(start_paused = true)]
    async fn a_change_ends_the_wait_and_one_that_shows_nothing_does_not() {
        let (changes, changed) = watch::channel(0);
        let title = Mutex::new("One");
        let since = with_title("One").revision();
        let before = Instant::now();
        let wait = wait_for_change(&since, changed, || with_title(*title.lock().unwrap()), || true);
        let events = async {
            tokio::time::sleep(Duration::from_secs(3)).await;
            // The round trip to a phone, say.
            changes.send_modify(|n| *n += 1);
            tokio::time::sleep(Duration::from_secs(4)).await;
            *title.lock().unwrap() = "Two";
            changes.send_modify(|n| *n += 1);
        };
        let (found, ()) = tokio::join!(wait, events);
        assert_eq!(found.unwrap().revision(), with_title("Two").revision());
        assert_eq!(before.elapsed(), Duration::from_secs(7) + GATHER);
    }

    #[tokio::test(start_paused = true)]
    async fn turning_the_api_off_ends_the_wait_without_an_answer() {
        let (changes, changed) = watch::channel(0);
        let on = AtomicBool::new(true);
        let since = with_title("One").revision();
        let wait = wait_for_change(&since, changed, || with_title("One"), || on.load(Ordering::Relaxed));
        let off = async {
            tokio::time::sleep(Duration::from_secs(2)).await;
            on.store(false, Ordering::Relaxed);
            changes.send_modify(|n| *n += 1);
        };
        let (found, ()) = tokio::join!(wait, off);
        assert!(found.is_none());
    }
}
