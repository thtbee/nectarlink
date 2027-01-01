// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Between what an iPhone says over Bluetooth and what the app shows for any
//! phone, both ways. Pure, so the tests drive it with a pretend iPhone.

use nectarlink_core::{
    CallCommand, CallState, Error, MediaAction, MediaPlayer, Notification,
    iphone_bridge::{BridgeCommand, CALL_PREFIX, PLAYER, VOLUME_STEPS},
};
use nectarlink_iphone_bt::{
    ams::Command,
    ancs::Action,
    runner::Status,
    session::{Act, ActError, Alert, Call, CallStage, Media, Part},
};
use nectarlink_protocol::messages::{BridgePart, BridgeState, NotificationAction};

use super::Worked;

/// The IDs of a notification's two buttons.
const POSITIVE: &str = "positive";
const NEGATIVE: &str = "negative";

pub fn notification(alert: Alert) -> Notification {
    let some = |text: String| (!text.trim().is_empty()).then_some(text);
    let button = |id: &str, title: Option<String>| {
        title.map(|title| NotificationAction { id: id.to_owned(), title, reply: false })
    };
    Notification {
        key: alert.key,
        app: alert.app,
        app_name: alert.app_name,
        title: some(alert.title),
        text: some(alert.message),
        sub: some(alert.subtitle),
        when: alert.when,
        actions: [button(POSITIVE, alert.positive), button(NEGATIVE, alert.negative)]
            .into_iter()
            .flatten()
            .collect(),
        silent: alert.silent,
        sounded: !alert.silent,
        ongoing: false,
        icon: None,
        image: None,
        live: None,
        conversation: None,
        // The iPhone doesn't say over Bluetooth.
        lock_screen: Default::default(),
    }
}

/// Every call an iPhone tells of is like one in an app (#434): answered,
/// declined and ended by the iPhone's own buttons, its sound on the iPhone.
/// One without those buttons can only be shown.
pub fn call(call: Call, now_ms: i64) -> CallState {
    let number = is_number(&call.name).then(|| call.name.clone());
    let state = match call.stage {
        CallStage::Ringing => "ringing",
        CallStage::Active => "active",
        CallStage::Ended => "ended",
    };
    let steered = call.stage == CallStage::Ended || call.ends;
    CallState {
        id: format!("{CALL_PREFIX}{}", call.id),
        state: state.into(),
        incoming: call.incoming,
        name: number.is_none().then_some(call.name).filter(|n| !n.trim().is_empty()),
        number,
        photo: None,
        missed: false,
        since: (call.stage == CallStage::Active).then_some(now_ms),
        controls: None,
        app: steered.then_some(call.app_name),
        quiet: None,
        silenced: false,
    }
}

/// Whether the iPhone shows who calls as a number, so this PC's own contacts
/// may know the name.
fn is_number(name: &str) -> bool {
    let digits = name.chars().filter(char::is_ascii_digit).count();
    digits >= 3
        && name
            .chars()
            .all(|c| c.is_ascii_digit() || c.is_whitespace() || "+-()./*#\u{202a}\u{202c}".contains(c))
}

pub fn player(media: &Media) -> MediaPlayer {
    let some = |text: &String| (!text.trim().is_empty()).then(|| text.clone());
    let has = |command: Command| media.commands.contains(&command);
    let either = has(Command::PlayPause);
    let actions = [
        ("play", has(Command::Play) || either),
        ("pause", has(Command::Pause) || either),
        ("next", has(Command::Next)),
        ("previous", has(Command::Previous)),
        (VOLUME_STEPS, has(Command::VolumeUp) && has(Command::VolumeDown)),
    ];
    MediaPlayer {
        id: PLAYER.into(),
        app: media.app.clone(),
        title: some(&media.title),
        artist: some(&media.artist),
        album: some(&media.album),
        playing: media.playing,
        duration: media.duration,
        position: media.position,
        actions: actions.iter().filter(|(_, on)| *on).map(|(name, _)| (*name).to_owned()).collect(),
        art_key: None,
        art: None,
    }
}

/// What to do on the iPhone for `command`; `playing` is what it plays now.
pub fn act(command: BridgeCommand, playing: Option<&Media>) -> Result<Act, Error> {
    Ok(match command {
        BridgeCommand::Dismiss(key) => Act::Clear(key),
        BridgeCommand::Action { key, action } => match action.as_str() {
            POSITIVE => Act::Press(key, Action::Positive),
            NEGATIVE => Act::Press(key, Action::Negative),
            _ => return Err(Error::Unsupported),
        },
        BridgeCommand::Call { id, command } => {
            let id = id.strip_prefix(CALL_PREFIX).and_then(|n| n.parse().ok()).ok_or(Error::NotFound)?;
            match command {
                CallCommand::Answer => Act::Call(id, Action::Positive),
                CallCommand::Decline => Act::Call(id, Action::Negative),
                _ => return Err(Error::Unsupported),
            }
        }
        // `iphone_calls` does it, where calls go through this PC.
        BridgeCommand::Dial(_) => return Err(Error::Unsupported),
        BridgeCommand::Volume { up } => Act::Media(if up { Command::VolumeUp } else { Command::VolumeDown }),
        BridgeCommand::Media(action) => {
            let media = playing.ok_or(Error::NotFound)?;
            let has = |command: Command| media.commands.contains(&command);
            let command = match action {
                MediaAction::Play if has(Command::Play) => Command::Play,
                MediaAction::Pause if has(Command::Pause) => Command::Pause,
                // One button for both: only when it changes something.
                MediaAction::Play if !media.playing => Command::PlayPause,
                MediaAction::Pause if media.playing => Command::PlayPause,
                MediaAction::Next => Command::Next,
                MediaAction::Previous => Command::Previous,
                _ => return Err(Error::Unsupported),
            };
            Act::Media(command)
        }
    })
}

/// How an act went, as the rest of the app understands it. A notification
/// that can't be cleared on the iPhone, or is gone from it, is cleared here,
/// which is what was asked for.
pub fn went(clearing: bool, result: Result<(), ActError>) -> Result<(), Error> {
    match result {
        Ok(()) => Ok(()),
        Err(ActError::Gone | ActError::Unsupported) if clearing => Ok(()),
        Err(ActError::Gone) => Err(Error::NotFound),
        Err(ActError::NotConnected) => Err(Error::Offline),
        Err(ActError::Unsupported) => Err(Error::Unsupported),
        Err(ActError::Refused) => Err(Error::Declined),
    }
}

/// What the features and the iPhone are told: something that worked once
/// stays on while the iPhone is away, until something is really in the way.
pub fn state(status: Status, worked: Worked) -> BridgeState {
    let gone = matches!(status, Status::NotPaired);
    let part = |now: Option<Part>, worked: bool, hidden: bool| match now {
        _ if gone || hidden => BridgePart::Blocked,
        Some(Part::Blocked) => BridgePart::Blocked,
        _ if worked => BridgePart::On,
        _ => BridgePart::Setup,
    };
    let parts = match status {
        Status::Connected(parts) | Status::NoNotifications(parts) => Some(parts),
        _ => None,
    };
    BridgeState {
        ancs: part(
            parts.map(|p| p.notifications),
            worked.notifications,
            matches!(status, Status::NoNotifications(_)),
        ),
        ams: part(parts.map(|p| p.media), worked.media, false),
        battery: part(parts.map(|p| p.battery), worked.battery, false),
        // `iphone_texts` says how these stand.
        ..BridgeState::default()
    }
}
