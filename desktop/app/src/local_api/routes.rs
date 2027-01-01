// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

pub(super) async fn route_request(req: HttpRequest) -> Reply {
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/devices") => handle_get_devices(),
        ("POST", "/v1/send") => handle_post_send(&req.body).await,
        ("GET", "/v1/clipboard") => handle_get_clipboard(),
        ("POST", "/v1/clipboard") => handle_post_clipboard(&req.body).await,
        ("POST", "/v1/notify") => handle_post_notify(&req.body).await,
        ("POST", "/v1/ring") => handle_post_ring(&req.body).await,
        ("POST", "/v1/play-on-phone") => handle_post_play_on_phone(&req.body).await,
        ("POST", "/v1/camera") => handle_post_camera(&req.body).await,
        ("GET", "/v1/timeline") => handle_get_timeline(&req.query),
        ("GET", "/v1/notifications") => handle_get_notifications(&req.query),
        ("GET", "/v1/messages") => handle_get_messages(&req.query).await,
        ("GET", "/v1/sessions") => controls::sessions(),
        ("POST", "/v1/session") => controls::set_session(&req.body).await,
        ("POST", "/v1/type") => controls::type_text(&req.body).await,
        ("POST", "/v1/phone-toggle") => controls::set_toggle(&req.body).await,
        ("GET", "/v1/widget") => widget::read(&req.query).await,
        ("POST", "/v1/widget") => widget::press(&req.body).await,
        ("POST", "/v1/island") => island::status(&req.body).await,
        ("POST", "/v1/page") => pages::read(&req.body).await,
        ("POST", "/v1/page-action") => pages::act(&req.body).await,
        _ => (404, "Not Found", json!({ "ok": false, "error": "not_found" })),
    }
}

pub(super) fn battery_json(battery: &nectarlink_core::Battery) -> Value {
    json!({
        "level": battery.level,
        "charging": battery.charging,
        // Minutes to full, while charging and the phone can tell.
        "fullInMinutes": battery.full_in.filter(|&minutes| battery.charging && minutes > 0),
    })
}

/// Whether a device is online, and how it's connected, as the API writes it.
pub(super) fn link_name(link: &LinkState) -> (bool, &'static str) {
    use nectarlink_core::ConnectionPath;
    match link {
        LinkState::Online { path, .. } => {
            let path = match path {
                ConnectionPath::Lan => "lan",
                ConnectionPath::Usb => "usb",
                ConnectionPath::Relay => "relay",
                ConnectionPath::Bluetooth => "bluetooth",
                ConnectionPath::UsbNetwork => "usbnet",
            };
            (true, path)
        }
        LinkState::Connecting => (false, "connecting"),
        LinkState::Offline { .. } => (false, "offline"),
    }
}

fn handle_get_devices() -> Reply {
    let epoch = private_epoch();
    let (ready, devices, policy) = with_state(|s| {
        let devices = s
            .devices
            .iter()
            .map(|d| {
                let (online, link_kind) = link_name(&d.link);
                json!({
                    "id": d.id.to_string(),
                    "name": d.info.name,
                    "nickname": crate::settings::nickname_for(&d.id.to_string()),
                    "platform": d.info.os,
                    "online": online,
                    "link": link_kind,
                    // Offline because its app isn't open, as an iPhone's is most of the day.
                    "asleep": d.asleep,
                    "battery": d.battery.as_ref().map(battery_json),
                    "ringing": s.ringing_devices.contains(&d.id),
                    "smsAllowed": feature_access(s, d.id, "messages.sms"),
                    "appWindowsAllowed": feature_access(s, d.id, "mirroring.app_windows"),
                    "controls": controls::controls_json(s, d.id),
                })
            })
            .collect::<Vec<_>>();
        let ready = matches!(s.status, Some(crate::state::CoreStatus::Ready { .. }));
        (ready, devices, epoch.and_then(|_| privacy::policy(s)))
    })
    .unwrap_or_default();
    // Turned off while this was read: say so, with nothing private.
    let epoch = epoch.filter(|&e| private_epoch() == Some(e));
    (
        200,
        "OK",
        json!({
            "ok": true,
            "api": API_LEVEL,
            "devices": devices,
            "devicesReady": ready,
            "privateMessages": epoch.is_some(),
            "privateReadEpoch": epoch.map(|e| e.to_string()),
            "notificationPolicy": epoch.and(policy),
            "localMessageThreads": true,
            "pageCacheV2": true,
        }),
    )
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct SendPayload {
    #[serde(default)]
    pub(super) device: Option<String>,
    #[serde(default)]
    pub(super) paths: Vec<String>,
    #[serde(default)]
    pub(super) text: Option<String>,
    #[serde(default)]
    pub(super) url: Option<String>,
}

async fn handle_post_send(body: &[u8]) -> Reply {
    let payload: SendPayload = match serde_json::from_slice(body) {
        Ok(p) => p,
        Err(_) => return (400, "Bad Request", json!({ "ok": false, "error": "invalid_json" })),
    };
    if payload.paths.is_empty()
        && payload.text.as_deref().unwrap_or("").trim().is_empty()
        && payload.url.as_deref().unwrap_or("").trim().is_empty()
    {
        return (400, "Bad Request", json!({ "ok": false, "error": "empty_send_payload" }));
    }

    let Ok(target) = target_device(payload.device.as_deref()) else { return no_device() };
    let Some(node) = try_node() else { return unavailable() };
    let Some(device) = target else { return no_device() };
    let has_files = match files_to_send(&payload).await {
        Ok(files) => !files.is_empty(),
        Err(reply) => return reply,
    };
    let gateway = match leave::gateway() {
        Ok(gateway) => gateway,
        Err(reply) => return reply,
    };
    let to = device.to_string();
    let url = payload.url.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let text = payload.text.as_deref().filter(|s| !s.is_empty());
    // Leave for all of it before any of it goes.
    let mut parts = Vec::new();
    if has_files {
        // A link at the top is left out, as one inside a folder is.
        let paths: Vec<&String> = payload.paths.iter().filter(|p| !Path::new(p).is_symlink()).collect();
        parts.push(("files.send", json!({ "device": to, "paths": paths }), "invalid_path"));
    }
    if let Some(url) = url {
        parts.push(("link.open", json!({ "device": to, "url": url }), "invalid_url"));
    }
    if let Some(text) = text {
        parts.push(("clipboard.set", json!({ "device": to, "text": text }), "invalid_text"));
    }
    let mut permits = Vec::new();
    for (action, args, invalid) in parts {
        match gateway.api(action, args).await {
            Ok(permit) => permits.push((action, permit)),
            Err(e) => {
                // The tool sends all of it again: what was allowed isn't asked about anew.
                let waits = e.code == nectarlink_actions::Code::ConfirmationPending;
                for (_, permit) in permits {
                    if waits { permit.waits() } else { permit.done(false) }
                }
                return leave::refused(&e, invalid);
            }
        }
    }
    let mut failed = None;
    for (action, permit) in permits {
        // As before the gateway: what follows something that failed isn't sent.
        let sent = match action {
            _ if failed.is_some() => Ok(false),
            "files.send" => send_permitted(&node, device, permit.files.clone()).await.map(|()| true),
            "link.open" => {
                crate::links::send_to(device, url.unwrap_or_default().to_owned());
                Ok(true)
            }
            _ => {
                let text = text.unwrap_or_default().to_owned();
                node.send_clipboard(device, text).await.map(|_| true).map_err(core_send_error)
            }
        };
        permit.done(matches!(sent, Ok(true)));
        failed = failed.or(sent.err());
    }
    failed.unwrap_or_else(|| (200, "OK", json!({ "ok": true })))
}

/// Sends the files behind `paths`, which the gateway let through.
async fn send_permitted(
    node: &nectarlink_core::Node,
    device: DeviceId,
    paths: Vec<PathBuf>,
) -> Result<(), Reply> {
    let files = tokio::task::spawn_blocking(move || nectarlink_actions::folders::outgoing(&paths))
        .await
        .map_err(|_| unavailable())?
        .map_err(|e| leave::refused(&e, "nothing_to_send"))?;
    node.send_files(device, files).await.map(|_| ()).map_err(core_send_error)
}

/// The files behind `payload`'s paths. None of them is an error (an empty
/// folder, a link), unless a URL or a text goes along.
pub(super) async fn files_to_send(
    payload: &SendPayload,
) -> Result<Vec<nectarlink_core::OutgoingFile>, Reply> {
    let paths: Vec<PathBuf> = payload.paths.iter().map(PathBuf::from).collect();
    let files = match tokio::task::spawn_blocking(move || nectarlink_core::outgoing_paths(&paths)).await {
        Ok(Ok(files)) => files,
        Ok(Err(err)) => return Err(core_send_error(err)),
        Err(_) => {
            return Err((500, "Internal Server Error", json!({ "ok": false, "error": "send_failed" })));
        }
    };
    let more = [&payload.url, &payload.text].into_iter().flatten().any(|s| !s.trim().is_empty());
    if files.is_empty() && !more {
        return Err((400, "Bad Request", json!({ "ok": false, "error": "nothing_to_send" })));
    }
    Ok(files)
}

fn core_send_error(err: nectarlink_core::Error) -> (u16, &'static str, Value) {
    match err {
        nectarlink_core::Error::QueueFull(q) => (
            429,
            "Too Many Requests",
            json!({ "ok": false, "error": "queue_full", "message": q.to_string() }),
        ),
        nectarlink_core::Error::Denied => (403, "Forbidden", json!({ "ok": false, "error": "denied" })),
        nectarlink_core::Error::TooLarge => {
            (413, "Payload Too Large", json!({ "ok": false, "error": "too_large" }))
        }
        nectarlink_core::Error::NotFound => (404, "Not Found", json!({ "ok": false, "error": "not_found" })),
        nectarlink_core::Error::Offline => (409, "Conflict", json!({ "ok": false, "error": "offline" })),
        other => (
            500,
            "Internal Server Error",
            json!({ "ok": false, "error": "send_failed", "message": other.to_string() }),
        ),
    }
}

fn handle_get_clipboard() -> (u16, &'static str, Value) {
    let text = read_pc_clipboard();
    let history = try_node()
        .map(|node| {
            node.clipboard_history(None)
                .into_iter()
                .take(20)
                .map(|item| {
                    let kind = match item.kind {
                        nectarlink_core::ClipboardItemKind::Text => "text",
                        nectarlink_core::ClipboardItemKind::Image => "image",
                    };
                    json!({
                        "id": item.id,
                        "kind": kind,
                        "preview": item.text,
                        "deviceName": item.device_name,
                        "incoming": item.incoming,
                        "timestamp": item.timestamp,
                        "pinned": item.pinned,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    (200, "OK", json!({ "ok": true, "text": text, "history": history }))
}

#[derive(Debug, Default, Deserialize)]
struct ClipboardPayload {
    pub(super) text: String,
    #[serde(default)]
    pub(super) device: Option<String>,
}

async fn handle_post_clipboard(body: &[u8]) -> (u16, &'static str, Value) {
    let payload: ClipboardPayload = match serde_json::from_slice(body) {
        Ok(p) => p,
        Err(_) => return (400, "Bad Request", json!({ "ok": false, "error": "invalid_json" })),
    };
    // A phone that isn't paired leaves the PC's clipboard alone too.
    let Ok(target) = target_device(payload.device.as_deref()) else { return no_device() };
    let gateway = match leave::gateway() {
        Ok(gateway) => gateway,
        Err(reply) => return reply,
    };
    let mut to = target.zip(try_node());
    let mut granted = match &to {
        Some((device, _)) => {
            gateway.api("clipboard.set", json!({ "device": device.to_string(), "text": payload.text })).await
        }
        None => gateway.api("clipboard.set", json!({ "text": payload.text })).await,
    };
    // Clipboard is off for that device: it's this PC's alone.
    if to.is_some() && granted.as_ref().is_err_and(|e| e.code == nectarlink_actions::Code::Denied) {
        to = None;
        granted = gateway.api("clipboard.set", json!({ "text": payload.text })).await;
    }
    let permit = match granted {
        Ok(permit) => permit,
        Err(e) => return leave::refused(&e, "invalid_text"),
    };
    if let Err(e) = write_pc_clipboard(&payload.text) {
        permit.done(false);
        return (500, "Internal Server Error", json!({ "ok": false, "error": e }));
    }
    // The PC has it either way; `sent` says whether a phone does too.
    let sent = match to {
        Some((device, node)) => node.send_clipboard(device, payload.text).await.is_ok(),
        None => false,
    };
    permit.done(true);
    (200, "OK", json!({ "ok": true, "sent": sent }))
}

#[derive(Debug, Default, Deserialize)]
struct NotifyPayload {
    pub(super) title: String,
    #[serde(default)]
    pub(super) body: Option<String>,
    #[serde(default)]
    pub(super) device: Option<String>,
}

async fn handle_post_notify(body: &[u8]) -> (u16, &'static str, Value) {
    let payload: NotifyPayload = match serde_json::from_slice(body) {
        Ok(p) => p,
        Err(_) => return (400, "Bad Request", json!({ "ok": false, "error": "invalid_json" })),
    };
    if payload.title.trim().is_empty() {
        return (400, "Bad Request", json!({ "ok": false, "error": "missing_title" }));
    }
    let full_title = match payload.body.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(b) => format!("{}: {b}", payload.title.trim()),
        None => payload.title.trim().to_owned(),
    };
    let Ok(target) = target_device(payload.device.as_deref()) else { return no_device() };
    let Some(node) = try_node() else { return unavailable() };
    let Some(device) = target else { return no_device() };
    let gateway = match leave::gateway() {
        Ok(gateway) => gateway,
        Err(reply) => return reply,
    };
    let args = json!({ "device": device.to_string(), "title": full_title });
    let permit = match gateway.api("phone.notify", args).await {
        Ok(permit) => permit,
        Err(e) => return leave::refused(&e, "missing_title"),
    };
    let task = TaskNotify {
        id: format!("api-{}", SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis())),
        title: permit.args["title"].as_str().unwrap_or_default().to_owned(),
        active: false,
        elapsed_ms: 0,
        exit_code: Some(0),
    };
    let sent = node.task_notify(target, task).await;
    permit.done(sent.is_ok());
    if let Err(err) = sent {
        return core_send_error(err);
    }
    (200, "OK", json!({ "ok": true }))
}

#[derive(Debug, Deserialize)]
pub(super) struct RingPayload {
    #[serde(default)]
    pub(super) device: Option<String>,
    /// `false` stops the ringing.
    #[serde(default = "ring_on")]
    pub(super) on: bool,
}

fn ring_on() -> bool {
    true
}

impl Default for RingPayload {
    fn default() -> Self {
        Self { device: None, on: ring_on() }
    }
}

async fn handle_post_ring(body: &[u8]) -> Reply {
    let payload: RingPayload = if body.is_empty() {
        RingPayload::default()
    } else {
        match serde_json::from_slice(body) {
            Ok(p) => p,
            Err(_) => return (400, "Bad Request", json!({ "ok": false, "error": "invalid_json" })),
        }
    };
    let (Ok(Some(device)), Some(node)) = (target_device(payload.device.as_deref()), try_node()) else {
        return no_device();
    };
    match ring(&node, device, payload.on).await {
        Ok(()) => (200, "OK", json!({ "ok": true, "on": payload.on })),
        Err(reply) => reply,
    }
}

/// Rings `device`, or stops it.
pub(super) async fn ring(node: &nectarlink_core::Node, device: DeviceId, on: bool) -> Result<(), Reply> {
    let gateway = leave::gateway()?;
    let action = if on { "device.ring" } else { "device.ring_stop" };
    let permit = gateway
        .api(action, json!({ "device": device.to_string() }))
        .await
        .map_err(|e| leave::refused(&e, "ring_failed"))?;
    let rung = node.ring(device, on).await.is_ok();
    permit.done(rung);
    if rung { Ok(()) } else { Err((502, "Bad Gateway", json!({ "ok": false, "error": "ring_failed" }))) }
}

/// Leave for a button nobody is asked about, so its row is all it needs.
pub(super) async fn button(action: &str, args: Value) -> Result<(), Reply> {
    let gateway = leave::gateway()?;
    let permit = gateway.api(action, args).await.map_err(|e| leave::refused(&e, "invalid_action"))?;
    permit.done(true);
    Ok(())
}

#[derive(Debug, Default, Deserialize)]
struct PlayOnPhonePayload {
    /// The PC player's ID; by default the one playing (else the first).
    #[serde(default)]
    pub(super) player: Option<String>,
}

/// Play on phone: what a player of this PC plays, on the phone.
async fn handle_post_play_on_phone(body: &[u8]) -> (u16, &'static str, Value) {
    let payload: PlayOnPhonePayload = if body.is_empty() {
        PlayOnPhonePayload::default()
    } else {
        match serde_json::from_slice(body) {
            Ok(p) => p,
            Err(_) => return (400, "Bad Request", json!({ "ok": false, "error": "invalid_json" })),
        }
    };
    let players = crate::media::local_views();
    let player = match payload.player {
        Some(id) => players.iter().find(|v| v.player.id == id),
        None => players.iter().find(|v| v.player.playing).or_else(|| players.first()),
    };
    let Some(player) = player.map(|v| v.player.id.clone()) else {
        return (404, "Not Found", json!({ "ok": false, "error": "nothing_playing" }));
    };
    if crate::play_on_phone::phone().is_none() {
        return (409, "Conflict", json!({ "ok": false, "error": "no_phone" }));
    }
    if let Err(reply) = button("media.play_on_phone", json!({})).await {
        return reply;
    }
    crate::play_on_phone::play(player.clone());
    (200, "OK", json!({ "ok": true, "player": player }))
}

#[derive(Debug, Default, Deserialize)]
struct CameraPayload {
    #[serde(default)]
    pub(super) mode: Option<String>,
    #[serde(default)]
    pub(super) device: Option<String>,
}

async fn handle_post_camera(body: &[u8]) -> (u16, &'static str, Value) {
    let payload: CameraPayload = if body.is_empty() {
        CameraPayload::default()
    } else {
        match serde_json::from_slice(body) {
            Ok(p) => p,
            Err(_) => return (400, "Bad Request", json!({ "ok": false, "error": "invalid_json" })),
        }
    };
    let mode = match payload.mode.as_deref().map(str::trim) {
        Some("scan") => "scan",
        Some("photo") | None | Some("") => "photo",
        Some(_) => return (400, "Bad Request", json!({ "ok": false, "error": "invalid_mode" })),
    };
    let Ok(Some(device)) = target_device(payload.device.as_deref()) else { return no_device() };
    let args = json!({ "device": device.to_string(), "kind": mode });
    if let Err(reply) = button("phone.camera", args).await {
        return reply;
    }
    if !crate::continuity_camera::start_for_device(device, mode) {
        return (409, "Conflict", json!({ "ok": false, "error": "camera_unavailable" }));
    }
    (200, "OK", json!({ "ok": true, "mode": mode }))
}

fn handle_get_timeline(query: &HashMap<String, String>) -> (u16, &'static str, Value) {
    let limit = query
        .get("limit")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(20)
        .clamp(1, nectarlink_core::MAX_TIMELINE_PAGE_LIMIT);
    let search = query.get("q").map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());

    let epoch = private_epoch();
    let entries = timeline_entries(limit as usize, epoch.is_some(), |offset| {
        try_node()?
            .timeline_page(&nectarlink_core::TimelineQuery {
                kind: None,
                device: None,
                search: search.clone(),
                offset,
                limit,
            })
            .ok()
    });
    // Turned off while this was read: none of it goes out.
    if epoch.is_some() && private_epoch() != epoch {
        return not_allowed();
    }
    let items = entries
        .into_iter()
        .map(|entry| {
            json!({
                "id": entry.id,
                "kind": entry.kind.as_str(),
                "direction": if entry.incoming { "incoming" } else { "outgoing" },
                "deviceId": entry.device_id.to_string(),
                "timestamp": entry.timestamp,
                "title": entry.title,
                "detail": entry.detail,
                "target": entry.target,
                "sizeBytes": entry.size_bytes,
            })
        })
        .collect::<Vec<_>>();
    (200, "OK", json!({ "ok": true, "items": items }))
}

/// Pages of the timeline read to fill one answer, when many are left out.
const TIMELINE_PAGES: usize = 10;

/// The newest `limit` entries from `page` (which starts at an offset). Notes
/// between the user's devices and photos are conversations and photos: they
/// answer only while Notifications and messages is on (`private`).
pub(super) fn timeline_entries(
    limit: usize,
    private: bool,
    mut page: impl FnMut(u32) -> Option<nectarlink_core::TimelinePage>,
) -> Vec<nectarlink_core::TimelineEntry> {
    use nectarlink_core::TimelineKind::{Message, Photo};
    let mut entries = Vec::new();
    let mut offset = 0;
    for _ in 0..TIMELINE_PAGES {
        let Some(read) = page(offset) else { break };
        offset += read.entries.len() as u32;
        let more = read.has_more && !read.entries.is_empty();
        entries.extend(read.entries.into_iter().filter(|e| private || !matches!(e.kind, Message | Photo)));
        if entries.len() >= limit || !more {
            break;
        }
    }
    entries.truncate(limit);
    entries
}

/// Most notifications in one answer.
const MAX_NOTIFICATIONS: u32 = 100;
/// Most SMS conversations asked of each phone.
pub(super) const SMS_THREADS: u32 = 60;
/// How long a phone gets to send its conversation list.
const SMS_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// The answer while reading notifications and messages is turned off.
pub(super) fn not_allowed() -> (u16, &'static str, Value) {
    (403, "Forbidden", json!({ "ok": false, "error": "not_allowed" }))
}

/// The paired device `?device=` names (an ID, an ID's start, or part of its
/// name); `Err` when it names none. No `?device=` is `Ok(None)`: all devices.
fn device_filter(query: &HashMap<String, String>) -> Result<Option<DeviceId>, NoSuchDevice> {
    let Some(q) = query.get("device").map(|s| s.trim()).filter(|s| !s.is_empty()) else { return Ok(None) };
    with_state(|s| find_device(s, q)).flatten().map(Some).ok_or(NoSuchDevice)
}

pub(super) fn unknown_device() -> (u16, &'static str, Value) {
    (404, "Not Found", json!({ "ok": false, "error": "unknown_device" }))
}

/// `GET /v1/notifications`: the phone notifications on this PC, newest first
/// (ongoing ones first, as in the feed). Apps hidden on the PC stay out.
fn handle_get_notifications(query: &HashMap<String, String>) -> (u16, &'static str, Value) {
    let Some(epoch) = private_epoch() else { return not_allowed() };
    let Ok(device) = device_filter(query) else { return unknown_device() };
    let limit =
        query.get("limit").and_then(|s| s.parse::<u32>().ok()).unwrap_or(20).clamp(1, MAX_NOTIFICATIONS)
            as usize;
    let items = with_state(|s| {
        s.notifications
            .iter()
            .filter(|n| device.is_none_or(|d| n.device == d))
            .filter(|n| s.app_rule(&n.notification.app) != crate::state::AppRule::Hidden)
            .take(limit)
            .map(|n| {
                let x = &n.notification;
                json!({
                    "id": x.key,
                    "key": x.key,
                    "deviceId": n.device.to_string(),
                    "app": x.app,
                    "appScope": privacy::app_scope(&x.app),
                    "appName": x.app_name,
                    "title": x.title,
                    "text": x.text,
                    "sub": x.sub,
                    "timestamp": x.when / 1000,
                    "timestampMs": x.when,
                    "silent": x.silent,
                    "ongoing": x.ongoing,
                })
            })
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    if private_epoch() != Some(epoch) {
        return not_allowed();
    }
    (200, "OK", json!({ "ok": true, "notifications": items }))
}

/// `GET /v1/messages`: conversations, newest first, with unread counts: SMS
/// and MMS from each connected phone, and chats from notifications (WhatsApp,
/// Signal...) kept on this PC.
async fn handle_get_messages(query: &HashMap<String, String>) -> (u16, &'static str, Value) {
    let Some(epoch) = private_epoch() else { return not_allowed() };
    let Ok(device) = device_filter(query) else { return unknown_device() };
    let devices = with_state(|s| {
        s.devices
            .iter()
            .filter(|d| device.is_none_or(|id| d.id == id))
            .map(|d| {
                (
                    d.id,
                    matches!(d.link, LinkState::Online { .. }) && d.info.os.eq_ignore_ascii_case("android"),
                )
            })
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    // The chats Messages lists. Those from apps hidden on the PC stay out, as their
    // notifications do (#530).
    let hidden = with_state(crate::state::AppState::hidden_apps).unwrap_or_default();
    let mut threads: Vec<(i64, Value)> = Vec::new();
    let mut unread_total: u32 = 0;
    if let Some(node) = try_node() {
        for (id, ask_phone) in devices {
            // The same numbers as the app shows, and no chat that's there as texts already.
            let news = crate::badges::news(id);
            let with_chats = leave::chats_allowed(&node, id);
            unread_total += crate::badges::conversations_with_news(id, with_chats);
            let chats = if with_chats { crate::messages::chat_threads_of(&node, id) } else { Vec::new() };
            for t in chats.into_iter().filter(|t| crate::messages::lists_chats_of(&t.app, &hidden)) {
                threads.push((
                    t.updated_ms,
                    json!({
                        "id": t.thread_id,
                        "deviceId": id.to_string(),
                        "kind": "chat",
                        "app": t.app,
                        "appName": if t.app_name.trim().is_empty() { &t.app } else { &t.app_name },
                        "title": t.title,
                        "group": t.is_group,
                        "lastMessage": t.snippet,
                        "unread": news.in_chat(&t),
                        "timestamp": t.updated_ms / 1000,
                    }),
                ));
            }
            if !ask_phone {
                continue;
            }
            // A phone that doesn't answer in time leaves its SMS out.
            if let Ok(Ok(list)) = tokio::time::timeout(SMS_WAIT, node.sms_threads(id, SMS_THREADS)).await {
                for t in list {
                    threads.push((
                        t.date,
                        json!({
                            "id": t.id,
                            "deviceId": id.to_string(),
                            "kind": "sms",
                            "app": "",
                            "appName": "SMS",
                            "title": crate::messages::title_of(&t),
                            "group": t.addresses.len() > 1,
                            "lastMessage": t.snippet,
                            "unread": news.in_texts(&t),
                            "timestamp": t.date / 1000,
                        }),
                    ));
                }
            }
        }
    }
    // Turned off while the phones answered: nothing goes out.
    if private_epoch() != Some(epoch) {
        return not_allowed();
    }
    threads.sort_by_key(|t| std::cmp::Reverse(t.0));
    let threads = threads.into_iter().map(|(_, t)| t).collect::<Vec<_>>();
    (200, "OK", json!({ "ok": true, "unreadTotal": unread_total, "threads": threads }))
}
