// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A phone starts its camera or microphone for this PC while another one's is
//! in use, perhaps in a meeting: the one in use stays, and a notification
//! offers to switch.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, MIRROR_NOTICE_MIC_IN_USE, MIRROR_NOTICE_WEBCAM_IN_USE, MIRROR_SCREEN};

use crate::{
    core_host,
    i18n::tr,
    platform::toast::{self, Toast},
};

pub const TOAST_GROUP: &str = "second-phone";
const ACTION_SWITCH: &str = "switch";
/// A phone that tries again within this time doesn't ask again.
const ASKED_LATELY: Duration = Duration::from_secs(10);

/// What the phone wants to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Use {
    Webcam,
    Microphone,
}

fn key(what: Use, phone: &DeviceId) -> String {
    let what = match what {
        Use::Webcam => "webcam",
        Use::Microphone => "mic",
    };
    format!("{what}/{phone}")
}

fn parse(key: &str) -> Option<(Use, DeviceId)> {
    let (what, phone) = key.split_once('/')?;
    let what = match what {
        "webcam" => Use::Webcam,
        "mic" => Use::Microphone,
        _ => return None,
    };
    Some((what, phone.parse().ok()?))
}

/// Tells `phone` why its camera or microphone went off again: another phone is the one in
/// use. A phone from before 0.1.9 doesn't know this and drops it.
pub fn say_in_use(what: Use, phone: DeviceId) {
    let Some(node) = core_host::node() else { return };
    let code = match what {
        Use::Webcam => MIRROR_NOTICE_WEBCAM_IN_USE,
        Use::Microphone => MIRROR_NOTICE_MIC_IN_USE,
    };
    core_host::spawn(async move {
        if let Err(e) = node.mirror_notice(phone, MIRROR_SCREEN, code).await {
            tracing::debug!(peer = %phone.short(), error = %e, "couldn't tell a phone that another one is in use");
        }
    });
}

/// Asks whether to go from the phone in use to `phone`, which was refused, and tells that
/// phone.
pub fn offer(what: Use, phone: DeviceId) {
    say_in_use(what, phone);
    static ASKED: Mutex<Option<HashMap<(Use, DeviceId), Instant>>> = Mutex::new(None);
    {
        let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
        let asked = asked.get_or_insert_with(HashMap::new);
        if asked.get(&(what, phone)).is_some_and(|at| at.elapsed() < ASKED_LATELY) {
            return;
        }
        asked.insert((what, phone), Instant::now());
    }
    let name = core_host::host().hub.read(|s| s.distinct_name(&phone));
    let (title, body) = match what {
        Use::Webcam => (
            tr!("App", "%1 wants to be the webcam", name),
            tr!("App", "Another phone stays the webcam until you switch."),
        ),
        Use::Microphone => (
            tr!("App", "%1 wants to be the microphone", name),
            tr!("App", "Another phone stays the microphone until you switch."),
        ),
    };
    toast::show(Toast {
        device: TOAST_GROUP.into(),
        key: key(what, &phone),
        title,
        body,
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: vec![(ACTION_SWITCH.into(), tr!("App", "Switch"))],
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    });
}

/// Switch, or a click, on the notification `key`.
pub fn on_toast(key: &str, action: Option<&str>) {
    match (action, parse(key)) {
        (Some(ACTION_SWITCH), Some((Use::Webcam, phone))) => crate::webcam::switch_to(phone),
        (Some(ACTION_SWITCH), Some((Use::Microphone, phone))) => crate::phone_mic::start(phone),
        (Some(_), _) => {}
        (None, _) => crate::bridge::app::request_activation(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notification_knows_its_phone_and_what_it_wants() {
        let phone = DeviceId([3; 32]);
        for what in [Use::Webcam, Use::Microphone] {
            assert_eq!(parse(&key(what, &phone)), Some((what, phone)));
        }
        assert_eq!(parse("webcam"), None);
        assert_eq!(parse("speaker/abc"), None);
    }
}
