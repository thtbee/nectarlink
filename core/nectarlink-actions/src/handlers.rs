// SPDX-License-Identifier: MPL-2.0
//! What each action does. Every handler gets checked arguments and a context
//! with the device already chosen and allowed; it calls the node or the host
//! and returns plain JSON. Outside text goes through `untrusted`.

use std::path::PathBuf;

use nectarlink_core::{CallCommand, LinkState, MediaAction, Transfer, TransferState};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    check::parse,
    def::HandlerFuture,
    error::{ActionError, Code},
    gateway::Ctx,
    untrusted::{
        FIELD_MAX, clean, clean_message, clean_notification, clean_opt, search_query, shown_contains,
        spelled_out,
    },
};

/// What the schema can't say about the arguments of an action here, checked
/// before the user is asked. Handlers use the same functions.
pub(crate) fn check(id: &str, args: &Value) -> Result<(), ActionError> {
    match id {
        "sms.send" => check_sms(&parse(args.clone())?),
        "call.dial" => check_number(&parse::<DialArgs>(args.clone())?.number),
        "call.control" => {
            let a: CallControlArgs = parse(args.clone())?;
            call_command(&a.command, a.digit.as_deref()).map(drop)
        }
        "link.open" => web_address(&parse::<LinkArgs>(args.clone())?.url).map(drop),
        "files.send" => parse::<FilesSendArgs>(args.clone())?
            .paths
            .iter()
            .try_for_each(|p| crate::paths::checked(p).map(drop)),
        "media.control" => {
            let a: MediaControlArgs = parse(args.clone())?;
            if matches!(a.action, MediaKind::Seek) && a.position_ms.is_none() {
                return Err(ActionError::invalid("seek needs position_ms."));
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn check_sms(a: &SmsSendArgs) -> Result<(), ActionError> {
    if a.to.is_empty() || a.to.len() > 10 {
        return Err(ActionError::invalid("Give 1 to 10 phone numbers."));
    }
    for n in &a.to {
        let digits = n.chars().filter(char::is_ascii_digit).count();
        if !(3..=20).contains(&digits) || !n.chars().all(|c| c.is_ascii_digit() || " +-()".contains(c)) {
            return Err(ActionError::invalid(format!("{n:?} isn't a phone number.")));
        }
    }
    if a.body.trim().is_empty() || a.body.chars().count() > 1600 {
        return Err(ActionError::invalid("The text must be 1 to 1600 characters."));
    }
    Ok(())
}

fn check_number(number: &str) -> Result<(), ActionError> {
    let digits = number.chars().filter(char::is_ascii_digit).count();
    if !(2..=20).contains(&digits) || !number.chars().all(|c| c.is_ascii_digit() || " +-()*#".contains(c)) {
        return Err(ActionError::invalid("That isn't a phone number."));
    }
    Ok(())
}

fn call_command(kind: &CallKind, digit: Option<&str>) -> Result<CallCommand, ActionError> {
    Ok(match kind {
        CallKind::Answer => CallCommand::Answer,
        CallKind::Decline => CallCommand::Decline,
        CallKind::Silence => CallCommand::Silence,
        CallKind::Mute => CallCommand::Mute(true),
        CallKind::Unmute => CallCommand::Mute(false),
        CallKind::Speaker => CallCommand::Speaker(true),
        CallKind::Earpiece => CallCommand::Speaker(false),
        CallKind::Hold => CallCommand::Hold(true),
        CallKind::Unhold => CallCommand::Hold(false),
        CallKind::Dtmf => {
            let digit = digit.and_then(|d| {
                let mut chars = d.chars();
                chars
                    .next()
                    .filter(|c| chars.next().is_none() && (c.is_ascii_digit() || *c == '*' || *c == '#'))
            });
            CallCommand::Dtmf(
                digit.ok_or_else(|| ActionError::invalid("dtmf needs one digit: 0-9, * or #."))?,
            )
        }
    })
}

fn web_address(url: &str) -> Result<&str, ActionError> {
    let url = url.trim();
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://"))
        || url.len() > 2048
        || url.contains(char::is_whitespace)
    {
        return Err(ActionError::invalid("Only http and https addresses can be opened."));
    }
    Ok(url)
}

fn ok() -> Value {
    json!({ "ok": true })
}

macro_rules! handler {
    ($name:ident, $input:ty, |$ctx:ident, $a:ident| $body:expr) => {
        pub fn $name(ctx: Ctx, args: Value) -> HandlerFuture {
            Box::pin(async move {
                let $ctx = ctx;
                let $a: $input = parse(args)?;
                $body
            })
        }
    };
}

// ---- Inputs ----

/// Only picks the device.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeviceOnly {
    /// Device id, id prefix or name. Optional when only one device is paired.
    pub device: Option<String>,
}

/// No arguments.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListArgs {
    pub device: Option<String>,
    /// Filter text.
    pub query: Option<String>,
    /// How many to return, 1 to 100.
    #[schemars(range(min = 1, max = 100))]
    pub limit: Option<u32>,
}

fn limit(l: Option<u32>) -> u32 {
    l.unwrap_or(20).clamp(1, 100)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NotificationKey {
    pub device: Option<String>,
    /// The notification's `key`, from notifications_list.
    pub key: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NotificationActionArgs {
    pub device: Option<String>,
    pub key: String,
    /// The action's `id`, from the notification's `actions`.
    pub action: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NotificationReplyArgs {
    pub device: Option<String>,
    pub key: String,
    /// The reply action's `id`, from the notification's `actions` (one with `takes_text`).
    pub action: String,
    #[schemars(length(min = 1, max = 4000))]
    pub text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhoneNotifyArgs {
    pub device: Option<String>,
    /// What the notice says.
    #[schemars(length(min = 1, max = 200))]
    pub title: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ThreadArgs {
    pub device: Option<String>,
    /// The thread's `id`, from sms_threads or chat_threads.
    pub thread: String,
    #[schemars(range(min = 1, max = 100))]
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SmsSendArgs {
    pub device: Option<String>,
    /// Phone numbers, 1 to 10.
    #[schemars(length(min = 1, max = 10))]
    pub to: Vec<String>,
    #[schemars(length(min = 1, max = 1600))]
    pub body: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChatReplyArgs {
    pub device: Option<String>,
    pub thread: String,
    #[schemars(length(min = 1, max = 4000))]
    pub text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DialArgs {
    pub device: Option<String>,
    pub number: String,
    /// A SIM id from call_sims, when the phone has more than one.
    pub sim: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CallKind {
    Answer,
    Decline,
    Silence,
    Mute,
    Unmute,
    Speaker,
    Earpiece,
    Hold,
    Unhold,
    Dtmf,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CallControlArgs {
    pub device: Option<String>,
    /// The call's id, from call_state.
    pub call: String,
    pub command: CallKind,
    /// For `dtmf`: one of 0-9, * or #.
    pub digit: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QueryArgs {
    pub query: Option<String>,
    #[schemars(range(min = 1, max = 100))]
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipboardSetArgs {
    #[schemars(length(min = 1, max = 100000))]
    pub text: String,
    /// Also put it on this device's clipboard.
    pub device: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HistoryPinArgs {
    /// The entry's `id`, from clipboard_history.
    pub id: String,
    pub pinned: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IdArgs {
    pub id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FilesSendArgs {
    pub device: Option<String>,
    /// Absolute paths of files or folders on this PC.
    #[schemars(length(min = 1, max = 100))]
    pub paths: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LinkArgs {
    pub device: Option<String>,
    /// An http or https address.
    pub url: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransferAction {
    Pause,
    Resume,
    Cancel,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransferControlArgs {
    /// The transfer's id, from transfers_list, files_send, photos_save or storage_save.
    pub id: String,
    pub action: TransferAction,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Play,
    Pause,
    Next,
    Previous,
    Seek,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MediaControlArgs {
    pub device: Option<String>,
    /// The player's id, from media_players.
    pub player: String,
    pub action: MediaKind,
    /// For `seek`, in milliseconds.
    pub position_ms: Option<u64>,
}

// ---- Core ----

handler!(devices_list, NoArgs, |ctx, _a| {
    let node = ctx.node()?;
    let devices = node.paired_devices()?;
    Ok(json!({
        "devices": devices
            .iter()
            .filter(|d| ctx.may_see(d.id, crate::def::Scope::Devices))
            .map(|d| {
                let (online, link) = match &d.link {
                    LinkState::Online { path, .. } => (true, format!("{path:?}").to_lowercase()),
                    LinkState::Connecting => (false, "connecting".to_owned()),
                    LinkState::Offline { .. } => (false, "offline".to_owned()),
                };
                json!({
                    "id": d.id.to_string(),
                    "name": clean(&d.info.name, 80),
                    "kind": format!("{:?}", d.info.kind).to_lowercase(),
                    "os": clean(&d.info.os, 40),
                    "online": online,
                    "link": link,
                    // An iPhone whose app isn't open: nothing is wrong, and what's sent waits.
                    "asleep": d.asleep,
                })
            })
            .collect::<Vec<_>>(),
        "_untrusted": ["devices[].name"],
    }))
});

handler!(device_get, DeviceOnly, |ctx, _a| {
    let node = ctx.node()?;
    let id = ctx.device()?;
    let matrix = node.capabilities(id)?;
    let toggles = node.device_toggles(id)?;
    Ok(json!({
        "id": id.to_string(),
        "features": matrix.features.iter().map(|(k, v)| (k.to_string(), json!(feature_state(v)))).collect::<serde_json::Map<_, _>>(),
        // Why the unsupported ones are: `iphone` means iOS never allows it,
        // `iphoneLater` that the iPhone app doesn't do it yet.
        "reasons": matrix.features.iter().filter_map(|(k, v)| match v {
            nectarlink_core::FeatureState::Unsupported { reason } => Some((k.to_string(), json!(reason.describe()))),
            _ => None,
        }).collect::<serde_json::Map<_, _>>(),
        "permissions": toggles.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<serde_json::Map<_, _>>(),
    }))
});

fn feature_state(s: &nectarlink_core::FeatureState) -> &'static str {
    use nectarlink_core::FeatureState as F;
    match s {
        F::Available => "available",
        F::Partial { .. } => "partial",
        F::Locked { .. } => "locked",
        _ => "unsupported",
    }
}

handler!(device_ring, DeviceOnly, |ctx, _a| {
    ctx.node()?.ring(ctx.device()?, true).await?;
    Ok(ok())
});

handler!(device_ring_stop, DeviceOnly, |ctx, _a| {
    ctx.node()?.ring(ctx.device()?, false).await?;
    Ok(ok())
});

// ---- Notifications ----

handler!(notifications_list, ListArgs, |ctx, a| {
    let device = ctx.device()?;
    let query = search_query(a.query.as_deref());
    let items: Vec<Value> = ctx
        .host
        .notifications()
        .into_iter()
        .filter(|(d, _)| *d == device)
        .map(|(_, n)| n)
        .filter(|n| query.as_deref().is_none_or(|q| notification_matches(n, q, ctx.show_codes)))
        .take(limit(a.limit) as usize)
        .map(|n| notification_json(&n, ctx.show_codes))
        .collect();
    Ok(
        json!({ "notifications": items, "_untrusted": ["notifications[].title", "notifications[].body", "notifications[].app_name", "notifications[].actions[].label"] }),
    )
});

/// The longest notification title an agent is shown.
const NOTIFICATION_TITLE_MAX: usize = 300;

/// A notification's title, text and button labels as an agent is shown them:
/// a one-time code in one is hidden in all ([`clean_notification`]).
fn notification_shown(
    n: &nectarlink_protocol::messages::Notification,
    show_codes: bool,
) -> (Option<String>, Option<String>, Vec<String>) {
    let labels: Vec<&str> = n.actions.iter().map(|a| a.title.as_str()).collect();
    clean_notification(
        n.title.as_deref().map(|t| (t, NOTIFICATION_TITLE_MAX)),
        n.text.as_deref().map(|t| (t, FIELD_MAX)),
        &labels,
        show_codes,
    )
}

fn notification_json(n: &nectarlink_protocol::messages::Notification, show_codes: bool) -> Value {
    let (title, body, labels) = notification_shown(n, show_codes);
    json!({
        "key": crate::ids::notification(&n.key),
        "app": clean(&n.app, 200),
        "app_name": clean(&n.app_name, 80),
        "title": title,
        "body": body,
        "posted": n.when,
        "ongoing": n.ongoing,
        "actions": n.actions.iter().zip(labels).map(|(a, label)| json!({ "id": a.id, "label": label, "takes_text": a.reply })).collect::<Vec<_>>(),
    })
}

/// Whether `query` (from [`search_query`]) occurs in a notification as
/// [`notification_json`] shows it, so a search can't find a hidden code.
fn notification_matches(
    n: &nectarlink_protocol::messages::Notification,
    query: &str,
    show_codes: bool,
) -> bool {
    let (title, body, _) = notification_shown(n, show_codes);
    n.app.to_lowercase().contains(query)
        || clean(&n.app_name, 80).to_lowercase().contains(query)
        || [title, body].iter().flatten().any(|shown| shown.to_lowercase().contains(query))
}

handler!(notifications_history, ListArgs, |ctx, a| {
    let device = ctx.device;
    let query = search_query(a.query.as_deref());
    let items: Vec<Value> = ctx
        .host
        .notification_history()
        .into_iter()
        .filter(|(d, _)| device.is_none() || Some(*d) == device)
        .filter(|(d, _)| ctx.may_see(*d, crate::def::Scope::Notifications))
        .map(|(_, n)| n)
        .filter(|n| query.as_deref().is_none_or(|q| notification_matches(n, q, ctx.show_codes)))
        .take(limit(a.limit) as usize)
        .map(|n| notification_json(&n, ctx.show_codes))
        .collect();
    Ok(
        json!({ "notifications": items, "_untrusted": ["notifications[].title", "notifications[].body", "notifications[].app_name", "notifications[].actions[].label"] }),
    )
});

handler!(notification_dismiss, NotificationKey, |ctx, a| {
    let device = ctx.device()?;
    if ctx.host.is_notification_hidden(device, &a.key) {
        return Err(ActionError::new(Code::NotFound, "No notification with that key."));
    }
    ctx.node()?.dismiss_notification(device, a.key).await?;
    Ok(ok())
});

handler!(notification_action, NotificationActionArgs, |ctx, a| {
    let device = ctx.device()?;
    if ctx.host.is_notification_hidden(device, &a.key) {
        return Err(ActionError::new(Code::NotFound, "No notification with that key."));
    }
    ctx.node()?.run_notification_action(device, a.key, a.action, None).await?;
    Ok(ok())
});

handler!(notification_reply, NotificationReplyArgs, |ctx, a| {
    let device = ctx.device()?;
    if ctx.host.is_notification_hidden(device, &a.key) {
        return Err(ActionError::new(Code::NotFound, "No notification with that key."));
    }
    ctx.node()?.run_notification_action(device, a.key, a.action, Some(a.text)).await.map_err(maybe_sent)?;
    Ok(ok())
});

handler!(phone_notify, PhoneNotifyArgs, |ctx, a| {
    let id = format!("agent-{}", data_encoding::HEXLOWER.encode(&rand::random::<[u8; 4]>()));
    let task = nectarlink_protocol::messages::TaskNotify {
        id,
        title: a.title,
        active: false,
        elapsed_ms: 0,
        exit_code: Some(0),
    };
    ctx.node()?.task_notify(Some(ctx.device()?), task).await?;
    Ok(ok())
});

// ---- Messages ----

handler!(sms_threads, ListArgs, |ctx, a| {
    let query = search_query(a.query.as_deref());
    // A search looks through as many conversations as the phone sends in one
    // answer, then keeps `limit` of those that match.
    let ask = if query.is_some() { nectarlink_protocol::messages::sms::MAX_PAGE } else { limit(a.limit) };
    let threads = ctx.node()?.sms_threads(ctx.device()?, ask).await?;
    let shown = threads
        .iter()
        .filter(|t| query.as_deref().is_none_or(|q| sms_thread_matches(t, q, ctx.show_codes)))
        .take(limit(a.limit) as usize);
    Ok(json!({ "threads": shown.map(|t| json!({
        "id": t.id,
        "addresses": t.addresses.iter().map(|a| clean(a, 80)).collect::<Vec<_>>(),
        "names": t.names.iter().map(|n| clean(n, 80)).collect::<Vec<_>>(),
        "snippet": clean_message(&t.snippet, SNIPPET_MAX, ctx.show_codes),
        "date": t.date,
        "unread": t.unread,
    })).collect::<Vec<_>>(), "_untrusted": ["threads[].addresses", "threads[].names", "threads[].snippet"] }))
});

/// The most characters of a conversation's snippet an agent is shown.
const SNIPPET_MAX: usize = 300;

/// Whether `query` (from [`search_query`]) occurs in a text conversation's
/// names, numbers or snippet as [`sms_threads`] shows them, so a search can't
/// find a hidden code. A number is also found written another way: "06 12"
/// finds `0612345678`.
fn sms_thread_matches(t: &nectarlink_core::SmsThread, query: &str, show_codes: bool) -> bool {
    let digits = number_digits(query);
    t.names.iter().any(|n| clean(n, 80).to_lowercase().contains(query))
        || t.addresses.iter().any(|a| {
            a.to_lowercase().contains(query)
                || digits
                    .as_deref()
                    .is_some_and(|d| a.chars().filter(char::is_ascii_digit).collect::<String>().contains(d))
        })
        || shown_contains(&t.snippet, SNIPPET_MAX, show_codes, query)
}

/// The digits of `query` when it is written like a phone number (digits, with
/// spaces, `+`, `-`, `(`, `)` or `.`), so it is found however a number is spaced.
fn number_digits(query: &str) -> Option<String> {
    let digits: String = query.chars().filter(char::is_ascii_digit).collect();
    (!digits.is_empty() && query.chars().all(|c| c.is_ascii_digit() || " +-().".contains(c)))
        .then_some(digits)
}

handler!(sms_messages, ThreadArgs, |ctx, a| {
    let msgs = ctx.node()?.sms_messages(ctx.device()?, a.thread, None, limit(a.limit)).await?;
    Ok(json!({ "messages": msgs.iter().map(|m| json!({
        "id": m.id,
        "from": if m.outgoing { "me".to_owned() } else { clean(&m.address, 40) },
        "body": clean_message(&m.body, FIELD_MAX, ctx.show_codes),
        "date": m.date,
        "outgoing": m.outgoing,
        "attachments": m.parts.iter().map(|p| json!({ "id": p.id, "mime": clean(&p.mime, 80), "size": p.size })).collect::<Vec<_>>(),
    })).collect::<Vec<_>>(), "_untrusted": ["messages[].from", "messages[].body", "messages[].attachments[].mime"] }))
});

/// Why a text or a reply didn't go, or that it may have gone. Then it's not to be tried again
/// by itself: whoever it's to could get it twice.
fn maybe_sent(error: nectarlink_core::Error) -> ActionError {
    match error {
        nectarlink_core::Error::Timeout => ActionError {
            retryable: false,
            ..ActionError::new(
                Code::Timeout,
                "The phone didn't answer in time, and may have sent the text. Look in the conversation before sending it again.",
            )
        },
        e => e.into(),
    }
}

handler!(sms_send, SmsSendArgs, |ctx, a| {
    check_sms(&a)?;
    let count = a.to.len();
    ctx.node()?.sms_send(ctx.device()?, a.to, a.body).await.map_err(maybe_sent)?;
    Ok(json!({ "sent": true, "recipients": count }))
});

fn require_chat_notifications(ctx: &Ctx, device: nectarlink_core::DeviceId) -> Result<(), ActionError> {
    if !ctx.may_see(device, crate::def::Scope::Notifications) {
        return Err(ActionError::new(Code::Denied, "Notifications are turned off for this device."));
    }
    Ok(())
}

handler!(chat_threads, ListArgs, |ctx, a| {
    let device = ctx.device()?;
    require_chat_notifications(&ctx, device)?;
    let query = search_query(a.query.as_deref());
    let threads = ctx.node()?.chat_threads(device);
    let shown = threads
        .iter()
        .filter(|t| !ctx.host.is_app_hidden(&t.app))
        .filter(|t| query.as_deref().is_none_or(|q| chat_thread_matches(t, q, ctx.show_codes)))
        .take(limit(a.limit) as usize);
    Ok(json!({ "threads": shown.map(|t| json!({
        "id": crate::ids::chat(&t.thread_id),
        "app_name": clean(&t.app_name, 80),
        "title": clean(&t.title, 200),
        "group": t.is_group,
        "snippet": clean_message(&t.snippet, SNIPPET_MAX, ctx.show_codes),
        "last_sender": clean_opt(t.last_sender.as_deref(), 80),
        "updated_ms": t.updated_ms,
        "unread": t.unread,
        "can_reply": t.active && t.reply_action_id.is_some(),
    })).collect::<Vec<_>>(), "_untrusted": ["threads[].app_name", "threads[].title", "threads[].snippet", "threads[].last_sender"] }))
});

/// Whether `query` (from [`search_query`]) occurs in a chat conversation's
/// title, app, last sender or snippet as [`chat_threads`] shows them, so a
/// search can't find a hidden code.
fn chat_thread_matches(t: &nectarlink_core::ChatThreadRecord, query: &str, show_codes: bool) -> bool {
    clean(&t.title, 200).to_lowercase().contains(query)
        || clean(&t.app_name, 80).to_lowercase().contains(query)
        || t.last_sender.as_deref().is_some_and(|s| clean(s, 80).to_lowercase().contains(query))
        || shown_contains(&t.snippet, SNIPPET_MAX, show_codes, query)
}

handler!(chat_messages, ThreadArgs, |ctx, a| {
    let device = ctx.device()?;
    require_chat_notifications(&ctx, device)?;
    let node = ctx.node()?;
    let Some(thread) = node.chat_thread(device, &a.thread).filter(|t| !ctx.host.is_app_hidden(&t.app)) else {
        return Err(ActionError::new(Code::NotFound, "No chat thread with that id."));
    };
    let msgs = node.chat_messages(device, &thread.thread_id, limit(a.limit));
    Ok(json!({ "messages": msgs.iter().map(|m| json!({
        "from": if m.self_sent { Some("me".to_owned()) } else { clean_opt(m.sender.as_deref(), 80) },
        "text": clean_message(&m.text, FIELD_MAX, ctx.show_codes),
        "time_ms": m.time_ms,
    })).collect::<Vec<_>>(), "_untrusted": ["messages[].from", "messages[].text"] }))
});

handler!(chat_reply, ChatReplyArgs, |ctx, a| {
    let device = ctx.device()?;
    require_chat_notifications(&ctx, device)?;
    let node = ctx.node()?;
    if node.chat_thread(device, &a.thread).is_none_or(|t| ctx.host.is_app_hidden(&t.app)) {
        return Err(ActionError::new(Code::NotFound, "No chat thread with that id."));
    }
    node.reply_chat_thread(device, &a.thread, a.text).await.map_err(maybe_sent)?;
    Ok(ok())
});

// ---- Calls and contacts ----

handler!(call_state, DeviceOnly, |ctx, _a| {
    let device = ctx.device()?;
    let calls: Vec<Value> =
        ctx.host.calls().into_iter().filter(|(d, _)| *d == device).map(|(_, c)| c).collect();
    Ok(json!({ "calls": calls, "_untrusted": ["calls[].number", "calls[].name"] }))
});

handler!(call_log, ListArgs, |ctx, a| {
    let entries = ctx.node()?.call_log(ctx.device()?, None, limit(a.limit)).await?;
    Ok(json!({ "calls": entries.iter().map(|e| json!({
        "number": clean(&e.number, 40),
        "name": clean_opt(e.name.as_deref(), 80),
        "direction": e.direction,
        "date": e.date,
        "duration_s": e.duration,
    })).collect::<Vec<_>>(), "_untrusted": ["calls[].number", "calls[].name"] }))
});

handler!(call_sims, DeviceOnly, |ctx, _a| {
    let mut sims = ctx.node()?.call_sims(ctx.device()?).await?;
    for sim in &mut sims.sims {
        sim.label = clean(&sim.label, 80);
    }
    Ok(serde_json::to_value(sims).unwrap_or_default())
});

handler!(call_dial, DialArgs, |ctx, a| {
    check_number(&a.number)?;
    ctx.node()?.call_dial(ctx.device()?, a.number, a.sim).await?;
    Ok(ok())
});

handler!(call_control, CallControlArgs, |ctx, a| {
    let command = call_command(&a.command, a.digit.as_deref())?;
    ctx.node()?.call_command(ctx.device()?, a.call, command).await?;
    Ok(ok())
});

handler!(contacts_search, ListArgs, |ctx, a| {
    let list = ctx.node()?.contacts(ctx.device()?, a.query, 0, limit(a.limit)).await?;
    Ok(json!({ "contacts": list.iter().map(|c| json!({
        "id": c.id,
        "name": clean(&c.name, 120),
        "numbers": c.numbers.iter().map(|n| clean(&n.number, 40)).collect::<Vec<_>>(),
        "starred": c.starred,
    })).collect::<Vec<_>>(), "_untrusted": ["contacts[].name", "contacts[].numbers"] }))
});

// ---- Clipboard ----

handler!(clipboard_get, NoArgs, |ctx, _a| {
    let text = ctx.host.pc_clipboard_read().map_err(ActionError::internal)?;
    Ok(json!({ "text": clean_message(&text, 20_000, ctx.show_codes), "_untrusted": ["text"] }))
});

/// Whether a clipboard history entry may be shown: clips from this PC
/// always, a device's clips only when `may_see` allows that device. Clips
/// kept before devices were recorded go by name, shown only when every
/// paired device with that name is allowed.
fn clip_visible(
    e: &nectarlink_core::ClipboardHistoryEntry,
    paired: &[(nectarlink_core::DeviceId, String)],
    may_see: impl Fn(nectarlink_core::DeviceId) -> bool,
) -> bool {
    match e.device_id {
        Some(device) => may_see(device),
        None if !e.incoming => true,
        None => {
            let mut named = paired.iter().filter(|(_, name)| *name == e.device_name).peekable();
            named.peek().is_some() && named.all(|(device, _)| may_see(*device))
        }
    }
}

pub(crate) fn clip_visible_for_id(
    node: &nectarlink_core::Node,
    id: &str,
    may_see: impl Fn(nectarlink_core::DeviceId) -> bool,
) -> Result<bool, ActionError> {
    let entries = node.clipboard_history(None);
    let Some(entry) = entries.iter().find(|e| e.id == id) else {
        return Ok(false);
    };
    let paired: Vec<_> = node.paired_devices()?.into_iter().map(|d| (d.id, d.info.name)).collect();
    Ok(clip_visible(entry, &paired, may_see))
}

handler!(clipboard_history, QueryArgs, |ctx, a| {
    let query = search_query(a.query.as_deref());
    let node = ctx.node()?;
    let entries = node.clipboard_history(query.as_deref());
    let paired: Vec<_> = node.paired_devices()?.into_iter().map(|d| (d.id, d.info.name)).collect();
    // The node matched the raw text; keep what still matches as shown, so a
    // search can't find a hidden code. Pictures have no text to hide.
    let shown = entries
        .iter()
        .filter(|e| clip_visible(e, &paired, |device| ctx.may_see(device, crate::def::Scope::Clipboard)))
        .filter(|e| {
            query.as_deref().is_none_or(|q| {
                e.kind == nectarlink_core::ClipboardItemKind::Image
                    || shown_contains(&e.text, FIELD_MAX, ctx.show_codes, q)
                    || e.device_name.to_lowercase().contains(q)
            })
        });
    Ok(json!({ "entries": shown.take(limit(a.limit) as usize).map(|e| json!({
        "id": e.id,
        "text": clean_message(&e.text, FIELD_MAX, ctx.show_codes),
        "pinned": e.pinned,
        "time": e.timestamp,
    })).collect::<Vec<_>>(), "_untrusted": ["entries[].text"] }))
});

handler!(clipboard_set, ClipboardSetArgs, |ctx, a| {
    ctx.host.pc_clipboard_write(&a.text).map_err(ActionError::internal)?;
    if let Some(device) = ctx.device {
        ctx.node()?.send_clipboard(device, a.text).await?;
    }
    Ok(ok())
});

handler!(clipboard_history_pin, HistoryPinArgs, |ctx, a| {
    let node = ctx.node()?;
    if !clip_visible_for_id(node, &a.id, |device| ctx.may_see(device, crate::def::Scope::Clipboard))? {
        return Err(ActionError::new(crate::error::Code::NotFound, "No clipboard entry with that id."));
    }
    if !node.pin_clipboard_history(&a.id, a.pinned) {
        return Err(ActionError::new(crate::error::Code::NotFound, "No clipboard entry with that id."));
    }
    Ok(ok())
});

handler!(clipboard_history_delete, IdArgs, |ctx, a| {
    let node = ctx.node()?;
    if !clip_visible_for_id(node, &a.id, |device| ctx.may_see(device, crate::def::Scope::Clipboard))? {
        return Err(ActionError::new(crate::error::Code::NotFound, "No clipboard entry with that id."));
    }
    match node.delete_clipboard_history(&a.id) {
        Ok(()) => Ok(ok()),
        Err(nectarlink_core::Error::NotFound) => {
            Err(ActionError::new(crate::error::Code::NotFound, "No clipboard entry with that id."))
        }
        Err(e) => Err(e.into()),
    }
});

// ---- Files ----

handler!(files_send, FilesSendArgs, |ctx, a| {
    let paths = a.paths.iter().map(|p| crate::paths::checked(p)).collect::<Result<Vec<PathBuf>, _>>()?;
    let paths = crate::folders::once(paths);
    ctx.check_sending(&paths)?;
    // A folder is walked file by file: not on the runtime's own threads.
    let files = tokio::task::spawn_blocking(move || nectarlink_core::outgoing_paths(&paths))
        .await
        .map_err(|e| ActionError::internal(e.to_string()))?
        .map_err(ActionError::from)?;
    crate::paths::check_contents(&files)?;
    if files.is_empty() {
        return Err(ActionError::invalid("Nothing to send there."));
    }
    let count = files.len();
    // They may wait long for the device: only these files go then, not what a link leads to.
    let files: Vec<_> = files
        .into_iter()
        .map(|f| match f.source {
            nectarlink_core::FileSource::Path(path) => nectarlink_core::OutgoingFile {
                source: nectarlink_core::FileSource::Resolved(path),
                name: f.name,
                folder: f.folder,
            },
            source => nectarlink_core::OutgoingFile { source, name: f.name, folder: f.folder },
        })
        .collect();
    let id = ctx.node()?.send_files(ctx.device()?, files).await?;
    Ok(json!({ "transfer_id": id, "files": count }))
});

handler!(link_open, LinkArgs, |ctx, a| {
    let url = web_address(&a.url)?.to_owned();
    let device = ctx.device()?;
    let node = ctx.node()?;
    // Offline, it waits and opens when the device is back, maybe days later.
    let queued = !crate::gateway::is_online(node, device)?;
    node.open_link(device, url).await?;
    Ok(json!({ "ok": true, "queued": queued }))
});

fn transfer_device(t: &Value) -> Option<nectarlink_core::DeviceId> {
    t.get("device").and_then(Value::as_str).and_then(|d| d.parse().ok())
}

pub(crate) fn may_see_transfer(ctx: &Ctx, device: nectarlink_core::DeviceId) -> bool {
    ctx.may_see(device, crate::def::Scope::Files)
        || (ctx.devices.is_none()
            && ctx
                .node()
                .is_ok_and(|n| matches!(n.device_toggles(device), Err(nectarlink_core::Error::NotPaired))))
}

/// Formats a core [`Transfer`] as the JSON object returned by `transfers.list`,
/// including `saved` paths once the transfer finishes.
pub fn transfer_json(t: &Transfer) -> Value {
    let state = match &t.state {
        TransferState::Requested => "requested",
        TransferState::Waiting => "waiting",
        TransferState::Running => "running",
        TransferState::Paused => "paused",
        TransferState::Done { .. } => "done",
        TransferState::Failed(_) => "failed",
        TransferState::Cancelled => "cancelled",
    };
    let mut obj = json!({
        "id": t.id,
        "device": t.device.to_string(),
        "direction": format!("{:?}", t.direction).to_lowercase(),
        "names": t.names.iter().take(20).map(|n| clean(n, 200)).collect::<Vec<_>>(),
        "files": t.files,
        "bytes_total": t.total,
        "bytes_done": t.done,
        "state": state,
    });
    if let TransferState::Done { saved } = &t.state
        && !saved.is_empty()
        && let Some(map) = obj.as_object_mut()
    {
        map.insert(
            "saved".into(),
            // The name comes from the sender. A path is used as it is, so a hidden
            // character is spelled out rather than left out.
            json!(saved.iter().map(|p| spelled_out(&p.to_string_lossy())).collect::<Vec<_>>()),
        );
    }
    obj
}

handler!(transfers_list, NoArgs, |ctx, _a| {
    let mut transfers: Vec<Value> = ctx
        .host
        .transfers()
        .into_iter()
        .filter(|t| transfer_device(t).is_none_or(|d| may_see_transfer(&ctx, d)))
        .collect();
    if let Ok(node) = ctx.node() {
        let mut extra = Vec::new();
        for t in node.storage_save_transfers() {
            if !ctx.may_see(t.device, crate::def::Scope::Files) {
                continue;
            }
            let entry = transfer_json(&t);
            if let Some(existing) =
                transfers.iter_mut().find(|v| v.get("id").and_then(Value::as_str) == Some(t.id.as_str()))
            {
                *existing = entry;
            } else {
                extra.push(entry);
            }
        }
        if !extra.is_empty() {
            extra.extend(transfers);
            transfers = extra;
        }
    }
    Ok(json!({ "transfers": transfers, "_untrusted": ["transfers[].names", "transfers[].saved"] }))
});

handler!(transfer_control, TransferControlArgs, |ctx, a| {
    let node = ctx.node()?;
    let owner = ctx
        .host
        .transfers()
        .into_iter()
        .find(|t| t.get("id").and_then(Value::as_str) == Some(a.id.as_str()))
        .and_then(|t| transfer_device(&t))
        .or_else(|| {
            node.send_queue(None).ok()?.into_iter().find(|item| item.id == a.id).map(|item| item.peer)
        })
        .or_else(|| node.storage_save_transfer(&a.id).map(|t| t.device));
    let Some(device) = owner else {
        return Err(ActionError::new(Code::NotFound, "No transfer with that id."));
    };
    if ctx.devices.as_ref().is_some_and(|set| !set.contains(&device.to_string())) {
        return Err(ActionError::new(
            Code::DeviceNotAllowed,
            "This agent isn't allowed to control transfers for that device.",
        ));
    }
    if !may_see_transfer(&ctx, device) {
        return Err(ActionError::new(Code::Denied, "Files sharing is turned off for that device."));
    }
    match a.action {
        TransferAction::Pause => node.pause_transfer(&a.id),
        TransferAction::Resume => node.resume_transfer(&a.id),
        TransferAction::Cancel => node.cancel_transfer(&a.id),
    }
    Ok(ok())
});

// ---- Media ----

handler!(media_players, DeviceOnly, |ctx, _a| {
    let device = ctx.device;
    let players: Vec<Value> = ctx
        .host
        .media_players()
        .into_iter()
        .filter(|(d, _)| device.is_none() || *d == device)
        // Across devices, only those this agent may use, with media allowed.
        .filter(|(d, _)| d.is_none_or(|d| ctx.may_see(d, crate::def::Scope::Media)))
        .map(|(d, p)| {
            json!({
                "device": d.map(|d| d.to_string()),
                "player": p.id,
                "app": clean(&p.app, 80),
                "title": clean_opt(p.title.as_deref(), 200),
                "artist": clean_opt(p.artist.as_deref(), 200),
                "playing": p.playing,
                "position_ms": p.position,
                "duration_ms": p.duration,
                "actions": p.actions,
            })
        })
        .collect();
    Ok(json!({ "players": players, "_untrusted": ["players[].title", "players[].artist", "players[].app"] }))
});

handler!(media_control, MediaControlArgs, |ctx, a| {
    let action = match a.action {
        MediaKind::Play => MediaAction::Play,
        MediaKind::Pause => MediaAction::Pause,
        MediaKind::Next => MediaAction::Next,
        MediaKind::Previous => MediaAction::Previous,
        MediaKind::Seek => MediaAction::Seek,
    };
    if matches!(action, MediaAction::Seek) && a.position_ms.is_none() {
        return Err(ActionError::invalid("seek needs position_ms."));
    }
    ctx.node()?.media_command(ctx.device()?, a.player, action, a.position_ms).await?;
    Ok(ok())
});

// ---- This PC ----

handler!(pc_lock, NoArgs, |ctx, _a| {
    ctx.host.pc_lock().map_err(ActionError::internal)?;
    Ok(ok())
});

#[cfg(test)]
mod notification_search_tests {
    use nectarlink_protocol::messages::Notification;

    use super::*;

    #[test]
    fn a_hidden_code_cannot_be_found_by_searching() {
        let n = Notification {
            key: "k".into(),
            app: "com.bank".into(),
            app_name: "Bank".into(),
            title: Some("Sign-in".into()),
            text: Some("Your login code is 482913".into()),
            sub: None,
            when: 1,
            actions: Vec::new(),
            silent: false,
            ongoing: false,
            sounded: false,
            icon: None,
            image: None,
            live: None,
            conversation: None,
        };
        let q = |s: &str| search_query(Some(s)).unwrap();
        for probe in ["4", "48", "482913"] {
            assert!(!notification_matches(&n, &q(probe), false), "{probe}");
            assert!(notification_matches(&n, &q(probe), true), "{probe} with codes allowed");
        }
        for shown in ["bank", "com.bank", "SIGN", "login code"] {
            assert!(notification_matches(&n, &q(shown), false), "{shown}");
        }
    }
}

#[cfg(test)]
mod clipboard_history_tests {
    use nectarlink_core::{ClipboardHistoryEntry, ClipboardItemKind, DeviceId};

    use super::*;

    const PIXEL: DeviceId = DeviceId([1; 32]);
    const TAB: DeviceId = DeviceId([2; 32]);
    const LAPTOP: DeviceId = DeviceId([3; 32]);

    fn clip(device_name: &str, device_id: Option<DeviceId>, incoming: bool) -> ClipboardHistoryEntry {
        ClipboardHistoryEntry {
            id: "clip_00000001".into(),
            kind: ClipboardItemKind::Text,
            text: "dinner at eight".into(),
            mime: None,
            device_name: device_name.into(),
            device_id,
            incoming,
            timestamp: 1_700_000_000,
            pinned: false,
        }
    }

    fn paired() -> Vec<(DeviceId, String)> {
        vec![(PIXEL, "Pixel".into()), (TAB, "Galaxy Tab".into()), (LAPTOP, "Pixel".into())]
    }

    // Only the Pixel may be seen: the tablet's clipboard sharing is off, or
    // the agent may not use it.
    fn only_pixel(device: DeviceId) -> bool {
        device == PIXEL
    }

    #[test]
    fn clips_from_a_hidden_device_are_left_out() {
        assert!(clip_visible(&clip("Pixel", Some(PIXEL), true), &paired(), only_pixel));
        assert!(!clip_visible(&clip("Galaxy Tab", Some(TAB), true), &paired(), only_pixel));
        // Sent on from here, it still came from the tablet.
        assert!(!clip_visible(&clip("Pixel", Some(TAB), false), &paired(), only_pixel));
    }

    #[test]
    fn clips_copied_on_this_pc_are_shown() {
        assert!(clip_visible(&clip("Galaxy Tab", None, false), &paired(), |_| false));
        assert!(clip_visible(&clip("", None, false), &[], |_| false));
    }

    #[test]
    fn older_clips_show_only_when_their_name_is_an_allowed_device() {
        assert!(clip_visible(&clip("Galaxy Tab", None, true), &paired(), |d| d == TAB));
        assert!(!clip_visible(&clip("Galaxy Tab", None, true), &paired(), only_pixel));
        assert!(!clip_visible(&clip("Old Phone", None, true), &paired(), |_| true), "no longer paired");
        // Two devices share the name and one is hidden: can't tell which.
        assert!(!clip_visible(&clip("Pixel", None, true), &paired(), only_pixel));
        assert!(clip_visible(&clip("Pixel", None, true), &paired(), |d| d != TAB));
    }
}

#[cfg(test)]
mod transfer_json_tests {
    use nectarlink_core::{DeviceId, Direction, Transfer, TransferFailure, TransferState};

    use super::*;

    fn sample(state: TransferState) -> Transfer {
        Transfer {
            id: "tr_1".into(),
            device: DeviceId([5; 32]),
            direction: Direction::Incoming,
            names: vec!["movie\u{202E}.mp4".into()],
            files: 1,
            total: 1024,
            done: 512,
            reading: None,
            state,
            recording: false,
            markers: Vec::new(),
            open_on_arrival: false,
            share_on_arrival: false,
        }
    }

    #[test]
    fn includes_saved_paths_only_when_done_and_cleans_names() {
        let running = transfer_json(&sample(TransferState::Running));
        assert_eq!(running["state"], "running");
        assert_eq!(running["bytes_done"], 512);
        assert_eq!(running["names"], json!(["movie.mp4"]));
        assert!(running.get("saved").is_none());

        let done =
            transfer_json(&sample(TransferState::Done { saved: vec![PathBuf::from("/tmp/movie.mp4")] }));
        assert_eq!(done["state"], "done");
        assert_eq!(done["saved"], json!(["/tmp/movie.mp4"]));

        let failed = transfer_json(&sample(TransferState::Failed(TransferFailure::Unreachable)));
        assert_eq!(failed["state"], "failed");
        assert!(failed.get("saved").is_none());

        let cancelled = transfer_json(&sample(TransferState::Cancelled));
        assert_eq!(cancelled["state"], "cancelled");
        assert!(cancelled.get("saved").is_none());
    }
}

#[cfg(test)]
mod thread_search_tests {
    use nectarlink_core::{ChatThreadRecord, DeviceId, SmsThread};

    use super::*;

    fn q(s: &str) -> String {
        search_query(Some(s)).unwrap()
    }

    fn sms(names: &[&str], addresses: &[&str], snippet: &str) -> SmsThread {
        SmsThread {
            id: "7".into(),
            addresses: addresses.iter().map(|a| (*a).to_owned()).collect(),
            names: names.iter().map(|n| (*n).to_owned()).collect(),
            snippet: snippet.into(),
            date: 1,
            unread: 0,
            fresh: None,
            photo: None,
        }
    }

    fn chat(title: &str, app_name: &str, last_sender: Option<&str>, snippet: &str) -> ChatThreadRecord {
        ChatThreadRecord {
            peer: DeviceId([1; 32]),
            thread_id: "t".into(),
            app: "org.chat".into(),
            app_name: app_name.into(),
            notification_key: "k".into(),
            reply_action_id: None,
            title: title.into(),
            is_group: false,
            snippet: snippet.into(),
            last_sender: last_sender.map(str::to_owned),
            updated_ms: 1,
            unread: 0,
            active: true,
            avatar: None,
            app_icon: None,
        }
    }

    #[test]
    fn a_text_conversation_is_found_by_name_number_or_snippet() {
        let t = sms(&["Ana Lima"], &["+33612345678"], "See you at noon");
        for found in ["ana", "LIMA", "+3361", "612345", "6 12 34 56", "(612) 345-678", "noon", "  see you  "]
        {
            assert!(sms_thread_matches(&t, &q(found), false), "{found}");
        }
        for missed in ["zzqqxx-nomatch", "bruno", "999", "midnight"] {
            assert!(!sms_thread_matches(&t, &q(missed), false), "{missed}");
        }
    }

    #[test]
    fn a_hidden_code_cannot_be_found_in_a_text_conversation() {
        let t = sms(&[], &["72975"], "Your login code is 482913");
        for probe in ["4", "48", "482913"] {
            assert!(!sms_thread_matches(&t, &q(probe), false), "{probe}");
            assert!(sms_thread_matches(&t, &q(probe), true), "{probe} with codes allowed");
        }
        assert!(sms_thread_matches(&t, &q("login code"), false));
        assert!(sms_thread_matches(&t, &q("729"), false));
    }

    #[test]
    fn a_chat_conversation_is_found_by_title_app_sender_or_snippet() {
        let t = chat("Climbing club", "Signal", Some("Bruno"), "Rope is in the car");
        for found in ["climbing", "SIGNAL", "bruno", "rope is"] {
            assert!(chat_thread_matches(&t, &q(found), false), "{found}");
        }
        for missed in ["zzqqxx-nomatch", "whatsapp", "org.chat", "ana"] {
            assert!(!chat_thread_matches(&t, &q(missed), false), "{missed}");
        }
        let code = chat("Bank", "Messages", None, "Your login code is 482913");
        assert!(!chat_thread_matches(&code, &q("4829"), false));
        assert!(chat_thread_matches(&code, &q("4829"), true));
    }

    #[test]
    fn only_a_number_like_query_matches_by_digits() {
        assert_eq!(number_digits("+33 6 12-34 (56).78").as_deref(), Some("33612345678"));
        assert_eq!(number_digits("ana 06"), None);
        assert_eq!(number_digits("+ -"), None);
    }
}
