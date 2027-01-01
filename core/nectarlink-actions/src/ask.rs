// SPDX-License-Identifier: MPL-2.0
//! What the confirmation window shows for a call: first who or what it
//! reaches, which stays in view whatever follows, then the rest in full. The
//! lines are made from the arguments as the action will get them, and name
//! people, apps and buttons rather than their IDs.
//!
//! Labels are plain English keys; the desktop app shows them translated.

use std::time::Duration;

use nectarlink_core::{DeviceId, Node};
use serde_json::Value;

use crate::{
    error::{ActionError, Code},
    folders::Sending,
    host::ActionHost,
    untrusted::{one_line, spelled_out},
};

pub(crate) type Line = (String, String);

/// The lines for one call.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Shown {
    /// Who or what it reaches, always in view.
    pub target: Vec<Line>,
    /// Everything else, which may scroll.
    pub details: Vec<Line>,
}

impl Shown {
    /// Puts the files a call sends in front: which ones, and the folder they're in.
    pub fn add_files(&mut self, sending: &Sending) {
        let (target, details) = sending.lines();
        drop(self.target.splice(0..0, target));
        drop(self.details.splice(0..0, details));
    }
}

/// The IDs of the photos action `id` is about, if it's about photos.
pub(crate) fn photo_ids(id: &str, args: &Value) -> Option<Vec<String>> {
    let ids = args.get("ids").filter(|_| matches!(id, "photos.save" | "photos.delete"))?;
    Some(ids.as_array()?.iter().filter_map(Value::as_str).map(str::to_owned).collect())
}

/// How long looking up names on the phone may hold up the window.
const NAMES_WAIT: Duration = Duration::from_secs(2);

/// The window's words for an upload that may replace a file.
const REPLACES: &str = "The file with that name, for good";

fn line(label: &str, value: impl Into<String>) -> Line {
    (label.to_owned(), value.into())
}

fn text<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn texts<'a>(args: &'a Value, key: &str) -> Vec<&'a str> {
    args.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect()
}

fn missing(what: &str) -> ActionError {
    ActionError::new(Code::NotFound, format!("No {what} with that id."))
}

/// The lines for action `id` called with `args`, from what this PC knows. An
/// action that names something this PC doesn't have is refused: the user
/// couldn't tell what they'd be approving.
pub(crate) fn lines(
    id: &str,
    args: &Value,
    device: Option<DeviceId>,
    node: Option<&Node>,
    host: &dyn ActionHost,
) -> Result<Shown, ActionError> {
    let mut shown = Shown::default();
    match id {
        "sms.send" => {
            shown.target.push(line("to", texts(args, "to").join("\n")));
            shown.details.push(line("message", text(args, "body")));
        }
        "chat.reply" => {
            let thread = device
                .zip(node)
                .and_then(|(device, node)| node.chat_thread(device, text(args, "thread")))
                .ok_or_else(|| missing("chat thread"))?;
            let label = if thread.is_group { "to group" } else { "to" };
            shown.target.push(line(label, one_line(&thread.title, 200)));
            shown.target.push(line("app", one_line(&thread.app_name, 80)));
            shown.details.push(line("message", text(args, "text")));
        }
        "notification.dismiss" | "notification.action" | "notification.reply" => {
            let key = text(args, "key");
            let (_, note) = host
                .notifications()
                .into_iter()
                .find(|(d, n)| Some(*d) == device && n.key == key)
                .ok_or_else(|| ActionError::new(Code::NotFound, "No notification with that key."))?;
            let title = note.title.as_deref().unwrap_or_default();
            shown.target.push(line("notification", one_line(title, 200)));
            shown.target.push(line("app", one_line(&note.app_name, 80)));
            if id != "notification.dismiss" {
                let button = note
                    .actions
                    .iter()
                    .find(|a| a.id == text(args, "action"))
                    .ok_or_else(|| missing("button on that notification"))?;
                shown.target.push(line("button", one_line(&button.title, 80)));
            }
            if id == "notification.reply" {
                shown.details.push(line("message", text(args, "text")));
            }
            // What the button is about: the amount, the place. It's part of what's approved,
            // so a notification that says something else by then isn't pressed.
            if id != "notification.dismiss"
                && let Some(says) = note.text.as_deref().filter(|t| !t.trim().is_empty())
            {
                let start: String = says.chars().take(2_000).collect();
                shown.details.push(line("text", lines_spelled_out(&start)));
            }
        }
        "call.dial" => {
            shown.target.push(line("to", spelled_out(text(args, "number"))));
            if !text(args, "sim").is_empty() {
                shown.details.push(line("sim", spelled_out(text(args, "sim"))));
            }
        }
        "call.control" => {
            let call = text(args, "call");
            let (_, call) = host
                .calls()
                .into_iter()
                .find(|(d, c)| Some(*d) == device && c.get("id").and_then(Value::as_str) == Some(call))
                .ok_or_else(|| missing("call"))?;
            let who: Vec<String> = ["name", "number"]
                .iter()
                .map(|key| one_line(text(&call, key), 80))
                .filter(|part| !part.is_empty())
                .collect();
            shown.target.push(line("call", if who.is_empty() { "?".into() } else { who.join(" · ") }));
            shown.target.push(line("does", text(args, "command")));
            if !text(args, "digit").is_empty() {
                shown.details.push(line("digit", spelled_out(text(args, "digit"))));
            }
        }
        "clipboard.history_delete" => {
            let clip = node
                .and_then(|node| node.clipboard_history(None).into_iter().find(|e| e.id == text(args, "id")))
                .ok_or_else(|| missing("clipboard entry"))?;
            let picture = clip.kind == nectarlink_core::ClipboardItemKind::Image;
            shown.target.push(line("from", one_line(&clip.device_name, 80)));
            shown.target.push(if picture {
                line("picture", one_line(clip.mime.as_deref().unwrap_or_default(), 80))
            } else {
                line("text", one_line(&clip.text, 200))
            });
        }
        // The files themselves go in front ([`Shown::add_files`]).
        "files.send" => {}
        "link.open" => {
            shown.target.push(line("address", spelled_out(text(args, "url").trim())));
        }
        "photos.save" | "photos.delete" => {
            shown.target.push(line("photos", texts(args, "ids").len().to_string()));
            if id == "photos.delete" {
                shown.target.push(line("does", "trash"));
            }
        }
        "storage.upload" => {
            shown.target.push(line("to", spelled_out(text(args, "path"))));
            if args.get("replace") == Some(&Value::Bool(true)) {
                shown.target.push(line("replaces", REPLACES));
            }
        }
        "storage.save" | "storage.mkdir" | "storage.delete" => {
            shown.target.push(line("path", spelled_out(text(args, "path"))));
        }
        "storage.rename" => {
            shown.target.push(line("from", spelled_out(text(args, "from"))));
            shown.target.push(line("to", spelled_out(text(args, "to"))));
        }
        "pc.power" => shown.target.push(line("does", text(args, "action"))),
        "island.status" => shown.target.push(line("app", spelled_out(text(args, "program")))),
        "phone.settings_set" => {
            shown.target.push(line("setting", text(args, "setting")));
            let value = match (args.get("on"), args.get("level"), args.get("mode")) {
                (Some(Value::Bool(true)), ..) => "on".to_owned(),
                (Some(Value::Bool(false)), ..) => "off".to_owned(),
                (_, Some(Value::Number(level)), _) => format!("{level}%"),
                (_, _, Some(Value::String(mode))) => mode.clone(),
                _ => String::new(),
            };
            shown.target.push(line("value", value));
        }
        "mirror.open" if text(args, "app").is_empty() => {
            shown.target.push(line("opens", "The phone's whole screen"));
        }
        "mirror.open" | "app.uninstall" => {
            shown.target.push(line("app", spelled_out(text(args, "app"))));
        }
        "transfer.accept" => {
            let wanted = text(args, "id");
            let transfer = host
                .transfers()
                .into_iter()
                .find(|t| t.get("id").and_then(Value::as_str) == Some(wanted))
                .ok_or_else(|| missing("transfer"))?;
            // Its name follows in `add_names`: a sender can drop out of the list
            // of devices nearby while the user decides.
            shown.target.push(line("from", text(&transfer, "device")));
            let names = texts(&transfer, "names").iter().map(|n| spelled_out(n)).collect::<Vec<_>>();
            let files = transfer.get("files").and_then(Value::as_u64).unwrap_or(names.len() as u64);
            shown.target.push(line("files", files.to_string()));
            shown.details.push(line("names", names.join("\n")));
        }
        _ => shown.details = arguments(args),
    }
    Ok(shown)
}

/// The arguments as they are, for an action without lines of its own.
fn arguments(args: &Value) -> Vec<Line> {
    let Value::Object(map) = args else { return Vec::new() };
    map.iter()
        .filter(|(key, _)| key.as_str() != "device")
        .map(|(key, value)| {
            let value = match value {
                Value::String(s) => lines_spelled_out(s),
                Value::Array(items) => items
                    .iter()
                    .map(|item| item.as_str().map_or_else(|| item.to_string(), spelled_out))
                    .collect::<Vec<_>>()
                    .join("\n"),
                other => other.to_string(),
            };
            (key.replace('_', " "), value)
        })
        .collect()
}

fn lines_spelled_out(text: &str) -> String {
    text.split('\n').map(spelled_out).collect::<Vec<_>>().join("\n")
}

/// Adds what may change while the window is open and isn't part of what's
/// approved: who has the number a text or a call goes to and what an app is
/// called, which only the phone knows, a nearby sender's name, and that a link
/// waits for its device. Without an answer in time the window shows the number
/// or package alone, which is what counts.
pub(crate) async fn add_names(id: &str, shown: &mut Shown, device: Option<DeviceId>, node: Option<&Node>) {
    if id == "transfer.accept"
        && let Some((_, from)) = shown.target.first_mut()
    {
        let peers = node.map(Node::localsend_peers).unwrap_or_default();
        *from = match peers.into_iter().find(|p| p.id.to_string() == *from) {
            Some(peer) => one_line(&peer.alias, 80),
            None => "An unknown device nearby".into(),
        };
        return;
    }
    let Some((device, node)) = device.zip(node) else { return };
    if id == "link.open" {
        if !crate::gateway::is_online(node, device).unwrap_or(true) {
            shown.target.push(line("opens", "When the device is connected again"));
        }
        return;
    }
    let looked_up = async {
        match id {
            "sms.send" | "call.dial" => {
                let to = shown.target.first().map(|(_, to)| to.clone())?;
                let mut named = Vec::new();
                for number in to.lines() {
                    let found =
                        node.contacts(device, Some(number.to_owned()), 0, 10).await.unwrap_or_default();
                    let name = found
                        .into_iter()
                        .find(|c| c.numbers.iter().any(|n| same_number(&n.number, number)))
                        .map(|c| one_line(&c.name, 80));
                    named.push(name.map_or_else(|| number.to_owned(), |name| format!("{name} ({number})")));
                }
                Some((0, named.join("\n")))
            }
            "mirror.open" | "app.uninstall" => {
                let (_, package) = shown.target.first()?;
                let app = node.mirror_apps(device).await.ok()?.into_iter().find(|a| a.pkg == *package)?;
                Some((0, format!("{} ({package})", one_line(&app.label, 80))))
            }
            _ => None,
        }
    };
    if let Ok(Some((at, value))) = tokio::time::timeout(NAMES_WAIT, looked_up).await
        && let Some(line) = shown.target.get_mut(at)
    {
        line.1 = value;
    }
}

/// Whether two ways of writing a phone number are the same one: the same
/// digits, or the same last nine when one has a country code.
fn same_number(a: &str, b: &str) -> bool {
    let digits = |n: &str| n.chars().filter(char::is_ascii_digit).collect::<String>();
    let (a, b) = (digits(a), digits(b));
    if a == b {
        return !a.is_empty();
    }
    let last = |n: &str| (n.len() >= 9).then(|| n[n.len() - 9..].to_owned());
    last(&a).is_some() && last(&a) == last(&b)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn numbers_match_with_and_without_a_country_code() {
        assert!(same_number("+33 6 12 34 56 78", "0612345678"));
        assert!(same_number("112", "112"));
        assert!(!same_number("112", "1112"));
        assert!(!same_number("+33612345678", "+33612345679"));
        assert!(!same_number("", ""));
    }

    #[test]
    fn other_arguments_show_everything_but_the_device() {
        let shown =
            arguments(&json!({ "body_text": "Late\u{202E}\nby 5", "to": ["+1", "+2"], "device": "x" }));
        assert_eq!(
            shown,
            [line("body text", "Late[U+202E]\nby 5"), line("to", "+1\n+2")],
            "hidden characters are spelled out"
        );
    }
}
