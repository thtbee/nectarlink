// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Shows that a phone or another PC is viewing this PC's screen or webcam, also with the main
//! window closed: a notification with Stop when it starts, a mark on the tray
//! icon with the phone in its tooltip, and Stop sharing in the tray's menu for
//! as long as it lasts.

use std::{
    sync::Mutex,
    time::{Duration, SystemTime},
};

use nectarlink_core::DeviceId;

use crate::{
    core_host,
    i18n::tr,
    platform::toast::{self, Toast},
    state::Changes,
};

pub const TOAST_GROUP: &str = "pc-sharing";
pub const ACTION_STOP: &str = "stop-sharing";
const TOAST_KEY: &str = "view";

/// A phone that turns or changes the picture's size starts its view anew: the
/// same view back within this time isn't announced again.
const SAME_VIEW: Duration = Duration::from_secs(15);

/// Another PC's view that comes back is announced each time, as its monitor comes
/// back by itself, but no more than once in this time: a bad connection drops often.
const PC_AGAIN: Duration = Duration::from_secs(60);

/// Who views what of this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct View {
    peer: DeviceId,
    camera: bool,
}

#[derive(Debug, Default)]
struct Sign {
    now: Option<View>,
    /// The last view, and when it ended. By the clock on the wall, which goes on
    /// while this PC sleeps.
    ended: Option<(View, SystemTime)>,
    /// The view announced last, and when.
    announced: Option<(View, SystemTime)>,
}

impl Sign {
    /// Takes in what's viewed now. `Some(true)` when a new view started,
    /// `Some(false)` when something else changed, `None` when nothing did. `pc`: it's
    /// another PC's.
    fn follow(&mut self, view: Option<View>, pc: bool, now: SystemTime) -> Option<bool> {
        if self.now == view {
            return None;
        }
        if let Some(before) = self.now {
            self.ended = Some((before, now));
        }
        self.now = view;
        let view = view?;
        // A clock set back since says nothing: announced then.
        let within = |last: Option<(View, SystemTime)>, time: Duration| {
            last.is_some_and(|(v, at)| v == view && now.duration_since(at).is_ok_and(|ago| ago < time))
        };
        let known = if pc { within(self.announced, PC_AGAIN) } else { within(self.ended, SAME_VIEW) };
        if !known {
            self.announced = Some((view, now));
        }
        Some(!known)
    }
}

static SIGN: Mutex<Sign> = Mutex::new(Sign { now: None, ended: None, announced: None });

/// Follows what phones view from now on. Call once the tray icon is up.
pub fn start() {
    core_host::host().hub.subscribe(Changes::REMOTE, || {
        follow();
        true
    });
}

fn follow() {
    // Play on phone was started here, for a player the user picked.
    let peer = crate::pc_mirror::active_peer().filter(|_| !crate::pc_mirror::is_watching());
    let view = peer.map(|peer| View { peer, camera: crate::pc_mirror::is_camera_active() });
    let pc = peer.is_some_and(|peer| crate::pc_viewers::is_pc(&peer));
    let mut sign = SIGN.lock().unwrap_or_else(|e| e.into_inner());
    let was = sign.now;
    let started = sign.follow(view, pc, SystemTime::now());
    if sign.now == was {
        return;
    }
    let label = view.map(|v| {
        if v.camera { tr!("App", "Stop sharing the webcam") } else { tr!("App", "Stop sharing the screen") }
    });
    #[cfg(any(windows, target_os = "linux"))]
    crate::platform::tray::set_sharing(label);
    #[cfg(target_os = "macos")]
    let _ = label;
    match view {
        None => toast::remove(TOAST_GROUP, TOAST_KEY),
        Some(view) if started == Some(true) => toast::show(notice(view)),
        Some(_) => {}
    }
}

fn notice(view: View) -> Toast {
    let name = core_host::host().hub.read(|s| s.distinct_name(&view.peer));
    let title = if view.camera {
        tr!("App", "%1 is viewing this PC's webcam", name)
    } else {
        tr!("App", "%1 is viewing this PC's screen", name)
    };
    let controls = !view.camera
        && crate::pc_viewers::is_pc(&view.peer)
        && crate::pc_viewers::control_in_question(&view.peer) == "on";
    Toast {
        device: TOAST_GROUP.into(),
        key: TOAST_KEY.into(),
        title,
        body: if controls { tr!("App", "It can use the mouse and keyboard too.") } else { String::new() },
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: vec![(ACTION_STOP.into(), tr!("App", "Stop sharing"))],
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    }
}

/// What the tray icon's tooltip says first while a phone views this PC.
pub fn tooltip() -> Option<String> {
    let view = SIGN.lock().unwrap_or_else(|e| e.into_inner()).now?;
    let name = core_host::host().hub.read(|s| s.distinct_name(&view.peer));
    Some(if view.camera {
        tr!("App", "NectarLink · sharing the webcam with %1", name)
    } else {
        tr!("App", "NectarLink · sharing the screen with %1", name)
    })
}

/// Stop, or a click, on the notification.
pub fn on_toast(action: Option<&str>) {
    match action {
        Some(ACTION_STOP) => crate::pc_mirror::stop_all(),
        Some(_) => {}
        None => crate::bridge::app::request_activation(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHONE: DeviceId = DeviceId([1; 32]);

    #[test]
    fn a_view_is_announced_once_and_a_turned_phone_is_the_same_view() {
        let (mut sign, t) = (Sign::default(), SystemTime::now());
        let screen = Some(View { peer: PHONE, camera: false });
        let webcam = Some(View { peer: PHONE, camera: true });
        assert_eq!(sign.follow(None, false, t), None);
        assert_eq!(sign.follow(screen, false, t), Some(true));
        assert_eq!(sign.follow(screen, false, t), None);
        // Turned: gone and back a moment later.
        assert_eq!(sign.follow(None, false, t), None);
        assert_eq!(sign.follow(screen, false, t + SAME_VIEW / 2), Some(false));
        assert_eq!(sign.follow(webcam, false, t + SAME_VIEW / 2), Some(true), "the webcam is another view");
        sign.follow(None, false, t + SAME_VIEW);
        assert_eq!(sign.follow(webcam, false, t + SAME_VIEW * 3), Some(true), "much later is a new view");
    }

    /// Its monitor comes back by itself, so its user hears of it, also after a short loss.
    #[test]
    fn a_pc_that_comes_back_is_announced_each_time_but_once_a_minute_at_most() {
        let (mut sign, t) = (Sign::default(), SystemTime::now());
        let at = |s| t + Duration::from_secs(s);
        let monitor = Some(View { peer: PHONE, camera: false });
        let mut back = |s| {
            sign.follow(None, true, at(s - 3));
            sign.follow(monitor, true, at(s))
        };
        assert_eq!(back(3), Some(true));
        assert_eq!(back(70), Some(true), "gone for 3 seconds");
        assert_eq!(back(90), Some(false), "and again right after");
        assert_eq!(back(131), Some(true));
        assert_eq!(sign.follow(monitor, true, at(300)), None, "it never went");
        // Asleep for the night, or the clock was set back.
        sign.follow(None, true, at(140));
        assert_eq!(sign.follow(monitor, true, t - Duration::from_secs(60)), Some(true));
    }
}
