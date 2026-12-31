// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `POST /v1/page` and `POST /v1/page-action` (API level 2): a phone's
//! Messages, Calls, Photos and Apps, and this PC's Deck, a page at a time, and
//! the actions on them. Reading a page never acts. An action runs only with
//! `confirm: true` and a `request_id` it hasn't seen, one at a time, and is
//! never retried: a phone that doesn't answer may still have done it.
//!
//! The shape follows what @vladikchi's Noctalia plugin asks for (D511).

use std::{
    collections::HashMap,
    future::Future,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use nectarlink_core::{
    CallCommand, CallLogEntry, ChatThreadRecord, DeviceId, Error, FeatureState, Node, PhoneApp, PhotoAlbum,
    SmsMessage, SmsThread,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    Reply, device_id, feature_access, feature_state, leave, privacy, private_epoch, try_node, with_state,
};

/// How long a phone gets to answer one page or action.
const PAGE_TIMEOUT: Duration = Duration::from_secs(20);
/// Most rows in one page, and the furthest a page may start.
const MAX_LIMIT: usize = 96;
const MAX_OFFSET: usize = 5000;
/// Rows in a page of conversations, messages or calls unless asked otherwise.
const DEFAULT_LIMIT: usize = 20;
/// Photos in a page unless asked otherwise, and at most: each needs a thumbnail.
const PHOTO_LIMIT: usize = 8;
const MAX_PHOTOS: usize = 24;
/// Apps in a page unless asked otherwise.
const APP_LIMIT: usize = 12;
/// Conversations asked of the phone, and chats kept, for one list.
const SOURCE_LIMIT: u32 = 100;
/// Messages of a chat from notifications kept on this PC.
const CHAT_HISTORY: u32 = 100;
/// Biggest thumbnail kept, as for the Photos page.
const MAX_THUMB_BYTES: usize = 128 * 1024;
/// A deck holds at most 8 pages of 24 tiles.
const MAX_DECK_TILES: usize = 192;
/// How long a used request ID is known: no tool repeats a request later.
const REQUEST_IDS_FOR: Duration = Duration::from_secs(24 * 60 * 60);
/// Most actions taken in that time.
const MAX_REQUEST_IDS: usize = 10_000;

/// How long a phone's lists are reused before it's asked again.
const SMS_LIST_FOR: Duration = Duration::from_secs(20);
const APPS_FOR: Duration = Duration::from_secs(300);
const ALBUMS_FOR: Duration = Duration::from_secs(300);

const SMS: &str = "messages.sms";
const CHATS: &str = "notifications.mirror";
const REPLY: &str = "notifications.reply";
const PHOTOS: &str = "files.recent_photos";
const APPS: &str = "mirroring.app_windows";

/// Pages that read a phone's private data: closed until Notifications and
/// messages is on (`localApiPrivate`).
const PRIVATE_PAGES: &[&str] = &["messages", "calls", "photos"];

/// A page to read.
#[derive(Debug, Deserialize)]
struct Query {
    #[serde(deserialize_with = "device_id")]
    device: DeviceId,
    page: String,
    /// Messages: a conversation (`chat:...` for a chat from notifications).
    #[serde(default)]
    thread: String,
    /// Photos: an album's ID.
    #[serde(default)]
    album: Option<String>,
    /// Older than this (Unix ms): SMS messages, calls, photos.
    #[serde(default)]
    before: Option<i64>,
    /// Photos: the last row of the page before, with `before`.
    #[serde(default)]
    before_id: String,
    #[serde(default)]
    offset: usize,
    /// Apps: part of a name or package.
    #[serde(default)]
    search: String,
    #[serde(default)]
    limit: Option<usize>,
    /// Ask the phone again instead of reusing a recent list.
    #[serde(default)]
    force: bool,
    /// Messages: only the chats kept on this PC, without asking the phone.
    #[serde(default)]
    local_only: bool,
    /// Messages: every conversation at once, for paging on the tool's side.
    #[serde(default)]
    thread_index: bool,
    /// Photos: the rows only, with thumbnails already on this PC.
    #[serde(default)]
    photo_rows_only: bool,
    /// Photos: thumbnails and albums for these rows only.
    #[serde(default)]
    photo_ids: Option<Vec<String>>,
}

fn reply(code: u16, reason: &'static str, error: &str) -> Reply {
    (code, reason, json!({ "ok": false, "error": error }))
}

fn bad(error: &str) -> Reply {
    reply(400, "Bad Request", error)
}

fn conflict(error: &str) -> Reply {
    reply(409, "Conflict", error)
}

fn short_text(text: &str, max: usize) -> bool {
    text.len() <= max && !text.chars().any(char::is_control)
}

fn valid_query(q: &Query) -> bool {
    let messages_list = q.page == "messages" && q.thread.is_empty();
    matches!(q.page.as_str(), "messages" | "calls" | "photos" | "apps" | "deck")
        && (!(q.local_only || q.thread_index) || messages_list)
        && (!q.photo_rows_only || (q.page == "photos" && q.photo_ids.is_none()))
        && q.photo_ids.as_ref().is_none_or(|ids| {
            q.page == "photos"
                && ids.len() <= MAX_PHOTOS
                && ids.iter().all(|id| !id.is_empty() && short_text(id, 256))
        })
        && q.thread.len() <= 1024
        && q.album.as_deref().is_none_or(|album| short_text(album, 256))
        && short_text(&q.before_id, 256)
        && short_text(&q.search, 256)
        && q.offset <= MAX_OFFSET
        && q.limit.is_none_or(|n| (1..=MAX_LIMIT).contains(&n))
}

/// `POST /v1/page`.
pub(super) async fn read(body: &[u8]) -> Reply {
    let Ok(query) = serde_json::from_slice::<Query>(body) else { return bad("invalid_json") };
    if !valid_query(&query) {
        return bad("invalid_page");
    }
    let private = PRIVATE_PAGES.contains(&query.page.as_str());
    let epoch = private_epoch();
    if private && epoch.is_none() {
        return super::not_allowed();
    }
    let result = tokio::time::timeout(PAGE_TIMEOUT, read_page(query)).await;
    // Turned off (or off and on) while the phone answered: nothing goes out.
    if private && private_epoch() != epoch {
        return super::not_allowed();
    }
    result.unwrap_or_else(|_| conflict("timeout"))
}

async fn read_page(q: Query) -> Reply {
    if q.page == "deck" {
        return (200, "OK", deck_page());
    }
    let Some(node) = try_node() else { return conflict("unavailable") };
    match q.page.as_str() {
        "messages" if q.thread.is_empty() => conversations(&q, &node).await,
        "messages" if q.thread.starts_with("chat:") => chat_history(&q, &node),
        "messages" => sms_history(q, &node).await,
        "calls" => calls(q, &node).await,
        "photos" => photos(q, &node).await,
        "apps" => apps(q, &node).await,
        _ => bad("invalid_page"),
    }
}

fn works(state: &Option<FeatureState>) -> bool {
    matches!(state, Some(FeatureState::Available | FeatureState::Partial { .. }))
}

/// Why `feature` doesn't work, as the app itself would say: what would unlock
/// it, or that the phone can't do it.
fn feature_denied(feature: &str, state: FeatureState) -> Reply {
    let mut body = json!({ "ok": false, "error": "feature_denied", "feature": feature });
    match state {
        FeatureState::Locked { upgrade } => {
            let (action, target) = upgrade.action.describe();
            body["upgrade"] = json!({ "action": action, "target": target });
        }
        FeatureState::Unsupported { reason } => {
            body["unsupported"] = json!(true);
            body["reason"] = json!(reason.describe());
        }
        FeatureState::Available | FeatureState::Partial { .. } => {}
    }
    (403, "Forbidden", body)
}

/// `Ok` when the phone is online and `feature` works on it.
fn gate(device: DeviceId, feature: &'static str) -> Result<(), Reply> {
    match with_state(|s| feature_state(s, device, feature)).flatten() {
        Some(FeatureState::Available | FeatureState::Partial { .. }) => Ok(()),
        Some(state) => Err(feature_denied(feature, state)),
        None => Err(conflict("unavailable")),
    }
}

/// A page of `rows`: from `offset`, at most `limit`, and whether more follow.
fn window(rows: Vec<Value>, offset: usize, limit: usize) -> Value {
    let more = rows.len() > offset.saturating_add(limit);
    let items = rows.into_iter().skip(offset).take(limit).collect::<Vec<_>>();
    json!({ "ok": true, "items": items, "more": more })
}

/// `limit + 1` rows to ask a phone for, to know whether more follow.
fn one_more(limit: usize) -> u32 {
    u32::try_from(limit.saturating_add(1)).unwrap_or(u32::MAX)
}

/// A phone's list, reused for a while, and when it was read. Each phone has a
/// lock of its own, held while it's asked: one that's slow to answer holds up
/// nobody else's list.
struct Cached<T> {
    device: DeviceId,
    list: tokio::sync::Mutex<Option<(Instant, Vec<T>)>>,
}

/// Two phones are kept at most.
type Cache<T> = Mutex<Vec<Arc<Cached<T>>>>;

static SMS_THREADS: Cache<SmsThread> = Mutex::new(Vec::new());
static PHONE_APPS: Cache<PhoneApp> = Mutex::new(Vec::new());
static ALBUMS: Cache<PhotoAlbum> = Mutex::new(Vec::new());

fn kept<T>(cache: &Cache<T>, device: DeviceId) -> Option<Arc<Cached<T>>> {
    cache.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|e| e.device == device).cloned()
}

/// `device`'s place in `cache`, the oldest one's if there's none left.
fn place<T>(cache: &Cache<T>, device: DeviceId) -> Arc<Cached<T>> {
    let mut entries = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(entry) = entries.iter().find(|e| e.device == device) {
        return entry.clone();
    }
    if entries.len() >= 2 {
        entries.remove(0);
    }
    let entry = Arc::new(Cached { device, list: tokio::sync::Mutex::new(None) });
    entries.push(entry.clone());
    entry
}

async fn cached<T: Clone>(
    cache: &Cache<T>,
    device: DeviceId,
    force: bool,
    keep_for: Duration,
    fetch: impl Future<Output = nectarlink_core::Result<Vec<T>>>,
) -> nectarlink_core::Result<Vec<T>> {
    let entry = place(cache, device);
    let mut list = entry.list.lock().await;
    if !force
        && let Some((at, items)) = list.as_ref()
        && at.elapsed() < keep_for
    {
        return Ok(items.clone());
    }
    let items = fetch.await?;
    *list = Some((Instant::now(), items.clone()));
    Ok(items)
}

/// The kept list, without waiting or asking the phone.
fn peek<T: Clone>(cache: &Cache<T>, device: DeviceId, keep_for: Duration) -> Option<Vec<T>> {
    let entry = kept(cache, device)?;
    let list = entry.list.try_lock().ok()?;
    list.as_ref().filter(|(at, _)| at.elapsed() < keep_for).map(|(_, items)| items.clone())
}

/// `new`: how many of its messages are, as the app counts them ([`crate::badges::News`]).
fn sms_row(thread: SmsThread, new: u32) -> (i64, Value) {
    let title = crate::messages::title_of(&thread);
    (
        thread.date,
        json!({
            "id": thread.id,
            "kind": "sms",
            "title": title,
            "subtitle": thread.snippet,
            "date": thread.date,
            "unread": new,
            "reply": true,
            "addresses": thread.addresses,
        }),
    )
}

fn chat_row(thread: ChatThreadRecord, new: u32, can_reply: bool) -> (i64, Value) {
    let app_name =
        if thread.app_name.trim().is_empty() { thread.app.clone() } else { thread.app_name.clone() };
    (
        thread.updated_ms,
        json!({
            "id": thread.thread_id,
            "kind": "chat",
            "title": thread.title,
            "subtitle": thread.snippet,
            "date": thread.updated_ms,
            "unread": new,
            "reply": can_reply && thread.can_reply(),
            "appName": app_name,
            "appScope": privacy::app_scope(&thread.app),
        }),
    )
}

/// Newest first; rows from one source keep their order on the same date.
fn conversation_page(mut rows: Vec<(i64, Value)>, everything: bool, offset: usize, limit: usize) -> Value {
    rows.sort_by_key(|(date, _)| std::cmp::Reverse(*date));
    let rows = rows.into_iter().map(|(_, row)| row).collect::<Vec<_>>();
    if everything {
        let all = rows.len();
        window(rows, 0, all)
    } else {
        window(rows, offset, limit)
    }
}

/// Texts from the phone and chats from notifications kept here, in one list.
/// One source failing leaves the other, marked as incomplete.
async fn conversations(q: &Query, node: &Node) -> Reply {
    let device = q.device;
    let (sms, chats) =
        with_state(|s| (feature_state(s, device, SMS), feature_state(s, device, CHATS))).unwrap_or_default();
    if !works(&sms) && !works(&chats) {
        return match sms {
            Some(state) => feature_denied(SMS, state),
            None => conflict("unavailable"),
        };
    }
    let mut rows = Vec::new();
    let mut sms_incomplete = false;
    let news = crate::badges::news(device);
    if works(&sms) && !q.local_only {
        match cached(&SMS_THREADS, device, q.force, SMS_LIST_FOR, node.sms_threads(device, SOURCE_LIMIT))
            .await
        {
            Ok(threads) => rows.extend(threads.into_iter().map(|t| {
                let new = news.in_texts(&t);
                sms_row(t, new)
            })),
            Err(_) => sms_incomplete = true,
        }
    }
    if works(&chats) && leave::chats_allowed(node, device) {
        let mut threads = crate::messages::chat_threads_of(node, device);
        threads.retain(|t| crate::messages::chat_app_visible(&t.app));
        // The rules as they are now that the phone has answered.
        with_state(|s| {
            if feature_access(s, device, CHATS) != Some(true) {
                return;
            }
            let can_reply = feature_access(s, device, REPLY) == Some(true);
            rows.extend(
                threads.into_iter().filter(|t| privacy::visible(s, &t.app)).take(SOURCE_LIMIT as usize).map(
                    |t| {
                        let new = news.in_chat(&t);
                        chat_row(t, new, can_reply)
                    },
                ),
            );
        });
    }
    let mut page = conversation_page(rows, q.thread_index, q.offset, q.limit.unwrap_or(DEFAULT_LIMIT));
    if sms_incomplete {
        page["smsIncomplete"] = json!(true);
    }
    (200, "OK", page)
}

/// A chat's last messages, as notifications brought them: not the app's
/// whole history.
fn chat_history(q: &Query, node: &Node) -> Reply {
    let device = q.device;
    if let Err(denied) = gate(device, CHATS) {
        return denied;
    }
    if !leave::chats_allowed(node, device) {
        return reply(403, "Forbidden", "denied");
    }
    let shown = node
        .chat_thread(device, &q.thread)
        .filter(|t| with_state(|s| privacy::visible(s, &t.app)).unwrap_or(false));
    let Some(thread) = shown else {
        return reply(404, "Not Found", "chat_unavailable");
    };
    let rows = node
        .chat_messages(device, &q.thread, CHAT_HISTORY)
        .into_iter()
        .map(|m| {
            json!({
                "id": m.id.to_string(),
                "title": m.sender.unwrap_or_default(),
                "subtitle": m.text,
                "date": m.time_ms,
                "outgoing": m.self_sent,
            })
        })
        .collect();
    let mut page = window(rows, q.offset, q.limit.unwrap_or(DEFAULT_LIMIT));
    let can_reply = with_state(|s| feature_access(s, device, REPLY) == Some(true)).unwrap_or(false);
    page["reply"] = json!(can_reply && thread.can_reply());
    page["appScope"] = json!(privacy::app_scope(&thread.app));
    (200, "OK", page)
}

fn sms_denied() -> Reply {
    reply(403, "Forbidden", "sms_denied")
}

fn message_row(m: SmsMessage) -> Value {
    json!({
        "id": m.id,
        "title": m.address,
        "subtitle": m.body,
        "date": m.date,
        "outgoing": m.outgoing,
        "status": m.status,
    })
}

async fn sms_history(q: Query, node: &Node) -> Reply {
    let device = q.device;
    match with_state(|s| feature_state(s, device, SMS)).flatten() {
        Some(FeatureState::Available | FeatureState::Partial { .. }) => {}
        Some(_) => return sms_denied(),
        None => return conflict("unavailable"),
    }
    let limit = q.limit.unwrap_or(DEFAULT_LIMIT);
    match node.sms_messages(device, q.thread, q.before, one_more(limit)).await {
        Ok(messages) => {
            let more = messages.len() > limit;
            let items = messages.into_iter().take(limit).map(message_row).collect::<Vec<_>>();
            (200, "OK", json!({ "ok": true, "items": items, "more": more, "reply": true }))
        }
        Err(Error::Denied) => sms_denied(),
        Err(_) => conflict("unavailable"),
    }
}

fn call_row(entry: CallLogEntry) -> Value {
    json!({
        "id": entry.id,
        "title": entry.name.unwrap_or_else(|| entry.number.clone()),
        "number": entry.number,
        "subtitle": entry.direction,
        "direction": entry.direction,
        "date": entry.date,
        "duration": entry.duration,
    })
}

/// The call ringing or going on for `device`, if any, and whether it rings.
/// Only this phone's: another phone ringing never hides its call.
fn current_call(device: DeviceId) -> Option<(nectarlink_core::CallState, bool)> {
    crate::calls::all().into_iter().find(|(d, ..)| *d == device).map(|(_, call, ringing)| (call, ringing))
}

/// Recent calls (with call history allowed), the call going on, and whether
/// the PC can dial and answer.
async fn calls(q: Query, node: &Node) -> Reply {
    let device = q.device;
    let Some((log, dial)) = with_state(|s| {
        super::online(s, device)
            .then(|| (feature_state(s, device, "calls.log"), feature_access(s, device, "calls.dial")))
    })
    .flatten() else {
        return conflict("unavailable");
    };
    let call = current_call(device);
    let control = call.as_ref().is_some_and(|(c, _)| crate::calls::can_control_call(device, c));
    let active = call.map(|(c, ringing)| {
        json!({
            "id": c.id,
            "state": c.state,
            "ringing": ringing,
            "incoming": c.incoming,
            "name": c.name,
            "number": c.number,
        })
    });
    let mut page = json!({
        "ok": true,
        "items": [],
        "more": false,
        "log": works(&log),
        "dial": dial == Some(true),
        "control": control,
        "active": active,
    });
    if works(&log) {
        let limit = q.limit.unwrap_or(DEFAULT_LIMIT);
        match node.call_log(device, q.before, one_more(limit)).await {
            Ok(entries) => {
                page["more"] = json!(entries.len() > limit);
                page["items"] = json!(entries.into_iter().take(limit).map(call_row).collect::<Vec<_>>());
            }
            Err(_) => return conflict("unavailable"),
        }
    }
    (200, "OK", page)
}

/// Thumbnails of `ids` already on this PC, by ID.
fn saved_thumbs(device: DeviceId, ids: &[String]) -> HashMap<String, String> {
    ids.iter()
        .filter_map(|id| {
            let path = crate::photos::thumb_path(device, id);
            path.is_file().then(|| (id.clone(), path.to_string_lossy().into_owned()))
        })
        .collect()
}

/// Thumbnails of `ids` (asking the phone for those missing here) and the
/// albums, and whether either is incomplete.
async fn photo_details(
    device: DeviceId,
    node: &Node,
    ids: Vec<String>,
    force: bool,
) -> (HashMap<String, String>, Option<Vec<PhotoAlbum>>, bool) {
    let mut paths = saved_thumbs(device, &ids);
    let missing = ids.into_iter().filter(|id| !paths.contains_key(id)).collect::<Vec<_>>();
    let thumbs = async {
        if missing.is_empty() { Ok(Vec::new()) } else { node.photo_thumbs(device, missing.clone()).await }
    };
    let albums = cached(&ALBUMS, device, force, ALBUMS_FOR, node.photo_albums(device));
    let (thumbs, albums) = tokio::join!(thumbs, albums);
    let incomplete = thumbs.is_err() || albums.is_err();
    if let Ok(thumbs) = thumbs
        && !thumbs.is_empty()
    {
        let written = tokio::task::spawn_blocking(move || {
            let mut written = HashMap::new();
            for thumb in thumbs {
                if missing.contains(&thumb.id)
                    && thumb.data.len() <= MAX_THUMB_BYTES
                    && let Some(path) = crate::photos::write_thumb(device, &thumb.id, &thumb.data)
                {
                    written.insert(thumb.id, path.to_string_lossy().into_owned());
                }
            }
            // The same age, file and size limits as the Photos page.
            if !written.is_empty() {
                crate::photos::prune_cache();
            }
            written
        })
        .await;
        paths.extend(written.unwrap_or_default());
    }
    (paths, albums.ok(), incomplete)
}

/// The phone's photos and videos, newest first, with thumbnails as files on
/// this PC (`thumbnailPath`) and the albums. Fetching an original is an
/// action.
async fn photos(q: Query, node: &Node) -> Reply {
    let device = q.device;
    if let Err(denied) = gate(device, PHOTOS) {
        return denied;
    }
    if let Some(ids) = q.photo_ids {
        let (paths, albums, incomplete) = photo_details(device, node, ids, q.force).await;
        let items = paths
            .into_iter()
            .map(|(id, path)| json!({ "id": id, "thumbnailPath": path }))
            .collect::<Vec<_>>();
        let mut page = json!({ "ok": true, "items": items, "photoDetailsIncomplete": incomplete });
        if let Some(albums) = albums {
            page["albums"] = json!(albums);
        }
        return (200, "OK", page);
    }
    let limit = q.limit.unwrap_or(PHOTO_LIMIT).min(MAX_PHOTOS);
    let album = q.album.filter(|a| !a.is_empty());
    let before = q.before.map(|date| (date, q.before_id));
    let rows = match crate::photos::list(node, device, album, before, one_more(limit)).await {
        Ok(rows) => rows,
        Err(_) => return conflict("unavailable"),
    };
    let more = rows.len() > limit;
    let rows = rows.into_iter().take(limit).collect::<Vec<_>>();
    let ids = rows.iter().map(|r| r.id.clone()).collect::<Vec<_>>();
    let (paths, albums) = if q.photo_rows_only {
        (saved_thumbs(device, &ids), peek(&ALBUMS, device, ALBUMS_FOR))
    } else {
        let (paths, albums, _) = photo_details(device, node, ids, q.force).await;
        (paths, albums)
    };
    let items = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.id,
                "title": r.name,
                "date": r.date,
                "size": r.size,
                "width": r.width,
                "height": r.height,
                "duration": r.duration,
                "thumbnailPath": paths.get(&r.id),
            })
        })
        .collect::<Vec<_>>();
    let mut page = json!({ "ok": true, "items": items, "more": more });
    if let Some(albums) = albums {
        page["albums"] = json!(albums);
    }
    (200, "OK", page)
}

/// Icons of `apps` as files on this PC, in the notification icon cache.
async fn app_icons(apps: &[PhoneApp]) -> HashMap<String, String> {
    let icons = apps
        .iter()
        .filter_map(|a| a.icon.as_ref().map(|png| (a.pkg.clone(), png.clone())))
        .collect::<Vec<_>>();
    if icons.is_empty() {
        return HashMap::new();
    }
    let data_dir = crate::core_host::host().data_dir.clone();
    tokio::task::spawn_blocking(move || {
        icons
            .into_iter()
            .filter_map(|(pkg, png)| {
                let path = crate::icons::save(&data_dir, &pkg, &png).ok()?;
                Some((pkg, path.to_string_lossy().into_owned()))
            })
            .collect::<HashMap<_, _>>()
    })
    .await
    .unwrap_or_default()
}

fn app_matches(app: &PhoneApp, search: &str) -> bool {
    search.is_empty() || app.label.to_lowercase().contains(search) || app.pkg.to_lowercase().contains(search)
}

/// The phone's apps that open in windows of their own, by name.
async fn apps(q: Query, node: &Node) -> Reply {
    let device = q.device;
    if let Err(denied) = gate(device, APPS) {
        return denied;
    }
    let apps = match cached(&PHONE_APPS, device, q.force, APPS_FOR, node.mirror_apps(device)).await {
        Ok(apps) => apps,
        Err(_) => return conflict("unavailable"),
    };
    let search = q.search.trim().to_lowercase();
    let matching = apps.into_iter().filter(|a| app_matches(a, &search)).collect::<Vec<_>>();
    let limit = q.limit.unwrap_or(APP_LIMIT);
    let more = matching.len() > q.offset.saturating_add(limit);
    let shown = matching.into_iter().skip(q.offset).take(limit).collect::<Vec<_>>();
    let icons = app_icons(&shown).await;
    let items = shown
        .into_iter()
        .map(|a| {
            json!({
                "id": nectarlink_core::app_key(&a.pkg, a.user_id),
                "title": a.label,
                "subtitle": a.pkg,
                "profile": a.profile_kind,
                "iconPath": icons.get(&a.pkg),
            })
        })
        .collect::<Vec<_>>();
    (200, "OK", json!({ "ok": true, "items": items, "more": more }))
}

/// The Deck's tiles that run on this PC, all at once: what they're called and
/// what kind of thing they do, never what they run or type.
fn deck_page() -> Value {
    let config = crate::deck::config();
    let items = config
        .pages
        .iter()
        .flat_map(|page| {
            // The touchpad opens on the phone: there's nothing to run here (#1704).
            page.tiles.iter().filter(|t| t.action != nectarlink_core::DeckAction::Touchpad).map(move |t| {
                json!({ "id": t.id, "title": t.label, "subtitle": page.name, "kind": t.action.kind() })
            })
        })
        .take(MAX_DECK_TILES)
        .collect::<Vec<_>>();
    json!({ "ok": true, "items": items, "more": false, "complete": true })
}

/// An action on a page.
#[derive(Debug, Deserialize)]
struct Action {
    #[serde(deserialize_with = "device_id")]
    device: DeviceId,
    action: String,
    request_id: String,
    #[serde(default)]
    confirm: bool,
    /// The row acted on: a chat, a photo, an app, a Deck tile or a call.
    #[serde(default)]
    id: String,
    /// A text or reply, or the number to dial.
    #[serde(default)]
    text: String,
    /// A new text's recipients.
    #[serde(default)]
    recipients: Vec<String>,
}

fn valid_action(a: &Action) -> bool {
    a.confirm
        && (16..=128).contains(&a.request_id.len())
        && a.request_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && a.id.len() <= 1024
        && a.text.len() <= 4096
        && a.recipients.len() <= 10
        && a.recipients.iter().all(|r| !r.trim().is_empty() && short_text(r, 128))
        && match a.action.as_str() {
            "sms" => !a.text.trim().is_empty() && !a.recipients.is_empty(),
            "reply" => a.id.starts_with("chat:") && !a.text.trim().is_empty(),
            "dial" => {
                !a.text.is_empty()
                    && a.text.len() <= 128
                    && a.text.chars().all(|c| c.is_ascii_digit() || "+*# ()-".contains(c))
            }
            "photo" | "app" | "deck" | "answer" | "decline" | "silence" => !a.id.is_empty(),
            _ => false,
        }
}

/// Request IDs taken, and when: each runs once, failed or not.
static REQUEST_IDS: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
/// One action at a time.
static RUNNING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn forget_old(ids: &mut HashMap<String, Instant>, now: Instant) {
    ids.retain(|_, at| now.saturating_duration_since(*at) < REQUEST_IDS_FOR);
}

/// `POST /v1/page-action`.
pub(super) async fn act(body: &[u8]) -> Reply {
    let Ok(action) = serde_json::from_slice::<Action>(body) else { return bad("invalid_json") };
    if !valid_action(&action) {
        return bad("invalid_action");
    }
    let _running = {
        let mut ids = REQUEST_IDS.lock().unwrap_or_else(|e| e.into_inner());
        let ids = ids.get_or_insert_default();
        forget_old(ids, Instant::now());
        if ids.contains_key(&action.request_id) {
            return conflict("duplicate_request");
        }
        if ids.len() >= MAX_REQUEST_IDS {
            return conflict("request_limit_restart_required");
        }
        // Busy doesn't take the ID: the same action may come again.
        let Ok(running) = RUNNING.try_lock() else { return conflict("busy") };
        ids.insert(action.request_id.clone(), Instant::now());
        running
    };
    // Nobody is asked about something that can't happen now.
    if let Err(refused) = possible(&action) {
        return refused;
    }
    let gateway = match leave::gateway() {
        Ok(gateway) => gateway,
        Err(refused) => return refused,
    };
    let (name, args) = asked_as(&action);
    let permit = match gateway.api(name, args).await {
        Ok(permit) => permit,
        Err(e) => return leave::refused(&e, "invalid_action"),
    };
    let mut action = action;
    // The text as the user was shown it.
    if let Some(text) = permit.args.get("body").or_else(|| permit.args.get("text")).and_then(Value::as_str) {
        action.text = text.to_owned();
    }
    let ran = tokio::time::timeout(PAGE_TIMEOUT, run(action)).await;
    permit.done(matches!(ran, Ok(Ok(_))));
    match ran {
        Ok(Ok(body)) => (200, "OK", body),
        Ok(Err(refused)) => refused,
        // It may have happened: the tool says so instead of trying again.
        Err(_) => conflict("uncertain_check_phone"),
    }
}

/// What the gateway knows an action as, and its arguments there.
fn asked_as(a: &Action) -> (&'static str, Value) {
    let device = a.device.to_string();
    match a.action.as_str() {
        "sms" => ("sms.send", json!({ "device": device, "to": a.recipients, "body": a.text })),
        "reply" => ("chat.reply", json!({ "device": device, "thread": a.id, "text": a.text })),
        "dial" => ("call.dial", json!({ "device": device, "number": a.text })),
        "photo" => ("photos.save", json!({ "device": device, "ids": [a.id] })),
        "app" => ("mirror.open", json!({ "device": device, "app": a.id })),
        "deck" => ("deck.run", json!({ "tile": a.id })),
        command => ("call.control", json!({ "device": device, "call": a.id, "command": command })),
    }
}

/// Whether an action can happen now: before the user is asked, and again after.
fn possible(a: &Action) -> Result<(), Reply> {
    if a.action == "deck" {
        return can_run_tile(&a.id);
    }
    let Some(node) = try_node() else { return Err(conflict("unavailable")) };
    let device = a.device;
    match a.action.as_str() {
        "sms" => gate(device, SMS),
        "reply" => {
            gate(device, REPLY)?;
            let open = node
                .chat_thread(device, &a.id)
                .filter(|t| t.can_reply() && with_state(|s| privacy::visible(s, &t.app)).unwrap_or(false));
            open.map(drop).ok_or_else(|| reply(404, "Not Found", "chat_unavailable"))
        }
        "dial" => gate(device, "calls.dial"),
        "photo" => {
            // The original comes to the PC: photos sit behind Notifications
            // and messages, as their page does.
            if private_epoch().is_none() {
                return Err(super::not_allowed());
            }
            gate(device, PHOTOS)
        }
        "app" => gate(device, APPS),
        _ => call_command(device, a).map(drop),
    }
}

/// Asked for, not known to be done: the phone doesn't confirm.
fn requested() -> Value {
    json!({ "ok": true, "accepted": true, "confirmation": "request_only" })
}

fn failed(_: Error) -> Reply {
    conflict("action_failed_check_phone")
}

async fn run(a: Action) -> Result<Value, Reply> {
    possible(&a)?;
    if a.action == "deck" {
        return run_tile(&a.id);
    }
    let Some(node) = try_node() else { return Err(conflict("unavailable")) };
    let device = a.device;
    match a.action.as_str() {
        "sms" => {
            node.sms_send(device, a.recipients, a.text).await.map_err(failed)?;
            Ok(requested())
        }
        "reply" => {
            node.reply_chat_thread(device, &a.id, a.text).await.map_err(failed)?;
            Ok(requested())
        }
        "dial" => {
            node.call_dial(device, a.text, None).await.map_err(failed)?;
            Ok(requested())
        }
        "photo" => {
            let transfer = node.fetch_photo(device, a.id).await.map_err(failed)?;
            Ok(json!({ "ok": true, "accepted": true, "transfer": transfer }))
        }
        "app" => open_app(device, &node, a.id).await,
        "answer" | "decline" | "silence" => control_call(device, &a),
        _ => Err(bad("invalid_action")),
    }
}

/// Opens one of the phone's apps in a window, if the phone still has it.
async fn open_app(device: DeviceId, node: &Node, key: String) -> Result<Value, Reply> {
    let find =
        |apps: Vec<PhoneApp>| apps.into_iter().find(|a| nectarlink_core::app_key(&a.pkg, a.user_id) == key);
    let app = match peek(&PHONE_APPS, device, APPS_FOR).and_then(find) {
        Some(app) => app,
        // Installed since the list was read, perhaps: ask again.
        None => find(
            cached(&PHONE_APPS, device, true, APPS_FOR, node.mirror_apps(device)).await.map_err(failed)?,
        )
        .ok_or_else(|| conflict("no_app"))?,
    };
    crate::mirror::start_app(device, key, app.label);
    Ok(requested())
}

/// Answers, declines or silences the call going on, as the PC's own buttons
/// do, but only the call the tool saw: never the next one.
fn control_call(device: DeviceId, a: &Action) -> Result<Value, Reply> {
    let command = call_command(device, a)?;
    crate::calls::command(device, a.id.clone(), command);
    Ok(requested())
}

/// The command for the call the tool saw, if it's still that one.
fn call_command(device: DeviceId, a: &Action) -> Result<CallCommand, Reply> {
    let Some((call, _)) = current_call(device).filter(|(c, _)| c.id == a.id) else {
        return Err(conflict("no_call"));
    };
    if !crate::calls::can_control_call(device, &call) {
        return Err(gate(device, "calls.control").err().unwrap_or_else(|| conflict("unavailable")));
    }
    Ok(match a.action.as_str() {
        "answer" => CallCommand::Answer,
        "decline" => CallCommand::Decline,
        _ => CallCommand::Silence,
    })
}

/// Whether a press restarts the PC, from inside a macro or toggle too. That's for the user: a
/// tool can't ask them here.
fn restarts(action: &nectarlink_core::DeckAction) -> bool {
    nectarlink_actions::deck::TileEffects::of(action).restarts
}

/// Runs a Deck tile as a press on the phone would.
fn run_tile(id: &str) -> Result<Value, Reply> {
    crate::deck::execute_tile(id).map_err(|_| conflict("action_failed"))?;
    Ok(requested())
}

fn can_run_tile(id: &str) -> Result<(), Reply> {
    let Some(tile) = crate::deck::current_tile(id) else { return Err(conflict("no_tile")) };
    if restarts(&tile.action) {
        return Err(reply(403, "Forbidden", "restart_not_allowed"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(fields: Value) -> Query {
        let mut fields = fields;
        fields["device"] = json!(DeviceId([7; 32]).to_string());
        serde_json::from_value(fields).unwrap()
    }

    #[test]
    fn a_tile_that_restarts_the_pc_is_the_users_to_press() {
        use nectarlink_core::{DeckAction, MacroStep};
        assert!(restarts(&DeckAction::RestartPc));
        let steps = vec![MacroStep { action: DeckAction::RestartPc, delay_ms: 0 }];
        assert!(restarts(&DeckAction::Macro { steps }));
        assert!(!restarts(&DeckAction::LockPc));
    }

    /// Every action reaches the gateway under a name and with arguments it takes.
    #[test]
    fn the_gateway_takes_each_action_as_its_asked() {
        for (action, id, text, name) in [
            ("sms", "", "hi", "sms.send"),
            ("reply", "chat:org.example:Sam", "hi", "chat.reply"),
            ("dial", "", "+1 555 0100", "call.dial"),
            ("photo", "media:1", "", "photos.save"),
            ("app", "org.example", "", "mirror.open"),
            ("deck", "tile_1", "", "deck.run"),
            ("answer", "call-1", "", "call.control"),
            ("decline", "call-1", "", "call.control"),
            ("silence", "call-1", "", "call.control"),
        ] {
            let action: Action = serde_json::from_value(json!({
                "device": DeviceId([7; 32]).to_string(), "action": action, "confirm": true,
                "request_id": "0123456789abcdef", "id": id, "text": text, "recipients": ["+15550100"],
            }))
            .unwrap();
            assert!(valid_action(&action), "{}", action.action);
            let (asked, args) = asked_as(&action);
            assert_eq!(asked, name);
            let def = nectarlink_actions::registry::all().iter().find(|a| a.id == asked).unwrap();
            (def.check)(&args).unwrap_or_else(|e| panic!("{asked}: {e}"));
            assert_ne!(def.confirm, nectarlink_actions::ConfirmRule::Never, "{asked}");
        }
    }

    #[test]
    fn pages_take_display_ids_and_stay_within_bounds() {
        for page in ["messages", "calls", "photos", "apps", "deck"] {
            assert!(valid_query(&query(json!({ "page": page }))), "{page}");
        }
        assert!(!valid_query(&query(json!({ "page": "contacts" }))));
        // The page of adb commands is for whoever sits at this PC (#1733).
        assert!(!valid_query(&query(json!({ "page": "adb" }))));
        // The binary form a core message would carry isn't an HTTP device.
        assert!(
            serde_json::from_value::<Query>(json!({ "device": DeviceId([7; 32]), "page": "calls" })).is_err()
        );
        assert!(
            serde_json::from_value::<Query>(json!({ "device": "not-a-device", "page": "calls" })).is_err()
        );
        for limit in [1, 12, 96] {
            assert!(valid_query(&query(json!({ "page": "apps", "limit": limit }))));
        }
        for limit in [0, 97, 10_000] {
            assert!(!valid_query(&query(json!({ "page": "calls", "limit": limit }))));
        }
        assert!(!valid_query(&query(json!({ "page": "calls", "offset": 5001 }))));
        assert!(!valid_query(&query(json!({ "page": "apps", "search": "x".repeat(257) }))));
        assert!(!valid_query(&query(json!({ "page": "photos", "before_id": "a\nb" }))));
    }

    #[test]
    fn progressive_reads_belong_to_their_own_page() {
        for (fields, expected) in [
            (json!({ "page": "messages", "local_only": true }), true),
            (json!({ "page": "messages", "thread_index": true, "limit": 7 }), true),
            (json!({ "page": "messages", "thread_index": true, "thread": "chat:one" }), false),
            (json!({ "page": "messages", "local_only": true, "thread": "42" }), false),
            (json!({ "page": "calls", "local_only": true }), false),
            (json!({ "page": "photos", "photo_rows_only": true }), true),
            (json!({ "page": "photos", "photo_ids": ["media:1"] }), true),
            (json!({ "page": "photos", "photo_ids": [] }), true),
            (json!({ "page": "photos", "photo_ids": vec!["media:1"; MAX_PHOTOS + 1] }), false),
            (json!({ "page": "photos", "photo_ids": [""] }), false),
            (json!({ "page": "photos", "photo_ids": ["media:1"], "photo_rows_only": true }), false),
            (json!({ "page": "calls", "photo_ids": [] }), false),
        ] {
            assert_eq!(valid_query(&query(fields.clone())), expected, "{fields}");
        }
    }

    #[test]
    fn a_window_says_whether_more_follow() {
        let rows = (0..12).map(|i| json!(i)).collect::<Vec<_>>();
        let page = window(rows.clone(), 5, 5);
        assert_eq!(page["items"], json!([5, 6, 7, 8, 9]));
        assert_eq!(page["more"], true);
        let last = window(rows, 10, 5);
        assert_eq!(last["items"], json!([10, 11]));
        assert_eq!(last["more"], false);
        assert_eq!(one_more(7), 8);
    }

    fn chat(app: &str, date: i64, can_reply: bool) -> ChatThreadRecord {
        ChatThreadRecord {
            peer: DeviceId([8; 32]),
            thread_id: format!("chat:{app}:Sam"),
            app: app.into(),
            app_name: String::new(),
            notification_key: "0|key".into(),
            reply_action_id: can_reply.then(|| "reply".into()),
            title: "Sam".into(),
            is_group: false,
            snippet: "On my way".into(),
            last_sender: None,
            updated_ms: date,
            unread: 1,
            active: true,
            avatar: None,
            app_icon: None,
        }
    }

    fn text(id: &str, date: i64) -> SmsThread {
        SmsThread {
            id: id.into(),
            addresses: vec!["+15550100".into()],
            names: vec!["Alex".into()],
            snippet: "See you at 6".into(),
            date,
            unread: 0,
            fresh: None,
            photo: None,
        }
    }

    #[test]
    fn conversations_mix_both_sources_newest_first() {
        let rows = vec![
            sms_row(text("41", 3_000), 0),
            chat_row(chat("org.example.chat", 4_000, true), 1, true),
            sms_row(text("42", 5_000), 2),
            // The phone offers a reply, but replies aren't allowed here.
            chat_row(chat("org.example.other", 1_000, true), 0, false),
        ];
        let all = conversation_page(rows.clone(), true, 3, 1);
        let items = all["items"].as_array().unwrap();
        assert_eq!(items.len(), 4);
        assert_eq!(all["more"], false);
        assert_eq!(items[0]["id"], "42");
        assert_eq!(items[0]["kind"], "sms");
        assert_eq!((&items[0]["unread"], &items[1]["unread"]), (&json!(2), &json!(1)));
        assert_eq!(items[0]["addresses"], json!(["+15550100"]));
        assert_eq!(items[1]["kind"], "chat");
        assert_eq!(items[1]["reply"], true);
        assert_eq!(items[1]["appName"], "org.example.chat");
        assert_eq!(items[1]["appScope"], json!(privacy::app_scope("org.example.chat")));
        assert!(!items[1].to_string().contains("\"app\""));
        assert_eq!(items[3]["reply"], false);

        let page = conversation_page(rows, false, 1, 2);
        assert_eq!(page["items"].as_array().unwrap().len(), 2);
        assert_eq!(page["items"][0]["kind"], "chat");
        assert_eq!(page["more"], true);
    }

    #[test]
    fn a_denied_feature_says_what_would_unlock_it() {
        use nectarlink_core::features::{Effort, Upgrade, UpgradeAction};
        let locked = FeatureState::Locked {
            upgrade: Upgrade {
                action: UpgradeAction::RaisePower(nectarlink_core::PowerLevel::Elevated),
                effort: Effort::Minutes(2),
            },
        };
        let (status, _, body) = feature_denied(APPS, locked);
        assert_eq!(status, 403);
        assert_eq!(body["error"], "feature_denied");
        assert_eq!(body["feature"], APPS);
        assert_eq!(body["upgrade"], json!({ "action": "raisePower", "target": "elevated" }));
    }

    #[tokio::test]
    async fn lists_are_reused_until_forced_and_kept_for_two_phones() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let cache: Cache<u32> = Mutex::new(Vec::new());
        let asked = AtomicUsize::new(0);
        let device = DeviceId([3; 32]);
        for force in [false, false, true, false] {
            let rows = cached(&cache, device, force, Duration::from_secs(60), async {
                asked.fetch_add(1, Ordering::Relaxed);
                Ok(vec![1, 2, 3])
            })
            .await
            .unwrap();
            assert_eq!(rows, vec![1, 2, 3]);
        }
        assert_eq!(asked.load(Ordering::Relaxed), 2);
        assert_eq!(peek(&cache, device, Duration::from_secs(60)), Some(vec![1, 2, 3]));
        assert_eq!(peek(&cache, device, Duration::ZERO), None);
        for n in [4, 5] {
            cached(&cache, DeviceId([n; 32]), false, Duration::from_secs(60), async { Ok(vec![9]) })
                .await
                .unwrap();
        }
        assert_eq!(cache.lock().unwrap().len(), 2);
        assert_eq!(peek(&cache, device, Duration::from_secs(60)), None);
        // A failed read keeps nothing.
        let other = DeviceId([6; 32]);
        assert!(
            cached::<u32>(&cache, other, false, Duration::from_secs(60), async { Err(Error::Offline) })
                .await
                .is_err()
        );
        assert_eq!(peek(&cache, other, Duration::from_secs(60)), None);
    }

    #[tokio::test]
    async fn a_phone_that_is_slow_to_answer_holds_up_no_other() {
        let cache: Cache<u32> = Mutex::new(Vec::new());
        let keep = Duration::from_secs(60);
        let (slow, quick) = (DeviceId([8; 32]), DeviceId([9; 32]));
        let waiting = cached(&cache, slow, false, keep, std::future::pending());
        let other = async {
            tokio::task::yield_now().await;
            cached(&cache, quick, false, keep, async { Ok(vec![7]) }).await
        };
        tokio::select! {
            biased;
            _ = waiting => panic!("it never answers"),
            rows = other => assert_eq!(rows.unwrap(), [7]),
        }
    }

    #[test]
    fn a_used_request_id_is_forgotten_after_a_day() {
        let start = Instant::now();
        let mut ids = HashMap::from([("old".to_owned(), start)]);
        forget_old(&mut ids, start + REQUEST_IDS_FOR / 2);
        assert_eq!(ids.len(), 1);
        ids.insert("new".to_owned(), start + REQUEST_IDS_FOR / 2);
        forget_old(&mut ids, start + REQUEST_IDS_FOR);
        assert_eq!(ids.into_keys().collect::<Vec<_>>(), ["new"]);
    }

    #[test]
    fn actions_need_confirmation_and_a_sound_request() {
        let action = |fields: Value| {
            let mut fields = fields;
            fields["device"] = json!(DeviceId([7; 32]).to_string());
            serde_json::from_value::<Action>(fields).unwrap()
        };
        let id = "test-request-0001";
        for (fields, expected) in [
            (json!({ "action": "dial", "request_id": id, "confirm": true, "text": "+1 (555) 0100" }), true),
            (json!({ "action": "dial", "request_id": id, "text": "+15550100" }), false),
            (json!({ "action": "dial", "request_id": id, "confirm": true, "text": "call me" }), false),
            (json!({ "action": "dial", "request_id": "short", "confirm": true, "text": "1" }), false),
            (
                json!({ "action": "dial", "request_id": "test request 0001", "confirm": true, "text": "1" }),
                false,
            ),
            (
                json!({ "action": "sms", "request_id": id, "confirm": true, "text": "Hi", "recipients": ["+15550100"] }),
                true,
            ),
            (json!({ "action": "sms", "request_id": id, "confirm": true, "text": "Hi" }), false),
            (
                json!({ "action": "sms", "request_id": id, "confirm": true, "text": " ", "recipients": ["1"] }),
                false,
            ),
            (
                json!({ "action": "reply", "request_id": id, "confirm": true, "id": "chat:a:b", "text": "Ok" }),
                true,
            ),
            (
                json!({ "action": "reply", "request_id": id, "confirm": true, "id": "42", "text": "Ok" }),
                false,
            ),
            (json!({ "action": "answer", "request_id": id, "confirm": true, "id": "call-1" }), true),
            (json!({ "action": "answer", "request_id": id, "confirm": true }), false),
            (json!({ "action": "uninstall", "request_id": id, "confirm": true, "id": "x" }), false),
        ] {
            assert_eq!(valid_action(&action(fields.clone())), expected, "{fields}");
        }
    }

    #[tokio::test]
    async fn an_action_runs_once_and_never_while_another_runs() {
        assert_eq!(act(b"{").await.2["error"], "invalid_json");
        let device = DeviceId([7; 32]).to_string();
        let unconfirmed =
            json!({ "device": device, "action": "dial", "request_id": "page-test-request-1", "text": "123" });
        assert_eq!(act(unconfirmed.to_string().as_bytes()).await.2["error"], "invalid_action");
        let mut confirmed = unconfirmed.clone();
        confirmed["confirm"] = json!(true);
        let body = confirmed.to_string();
        {
            let _other = RUNNING.lock().await;
            assert_eq!(act(body.as_bytes()).await.2["error"], "busy");
        }
        // Busy didn't take the ID; without a running app there's no phone.
        assert_eq!(act(body.as_bytes()).await.2["error"], "unavailable");
        assert_eq!(act(body.as_bytes()).await.2["error"], "duplicate_request");
    }

    #[tokio::test]
    async fn reading_a_page_needs_a_running_app_except_the_deck() {
        let device = DeviceId([7; 32]).to_string();
        assert_eq!(read(b"{").await.2["error"], "invalid_json");
        let bad_page = json!({ "device": device, "page": "settings" }).to_string();
        assert_eq!(read(bad_page.as_bytes()).await.2["error"], "invalid_page");
        let apps = json!({ "device": device, "page": "apps" }).to_string();
        let (status, _, body) = read(apps.as_bytes()).await;
        assert_eq!(status, 409);
        assert_eq!(body["error"], "unavailable");
        let deck = json!({ "device": device, "page": "deck" }).to_string();
        let (status, _, body) = read(deck.as_bytes()).await;
        assert_eq!(status, 200);
        assert_eq!(body["complete"], true);
        assert!(body["items"].as_array().unwrap().len() <= MAX_DECK_TILES);
    }
}
