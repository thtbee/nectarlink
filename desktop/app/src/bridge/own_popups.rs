// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `OwnPopups`: QML singleton for NectarLink's own pop-ups for phone
//! notifications (`crate::own_popups`), and what the user does with them.

use std::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::QString;

use crate::{
    notifications::{OwnPopupEvent, clear_own_popups, on_own_popup},
    own_popups,
    state::Changes,
};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// The pop-ups, newest first, as JSON: [{ "id", "title", "text",
        /// "source": app and phone, "icon": a file URL or "", "image": for
        /// `NotificationList.picture`, "actions": [{ "id", "title" }],
        /// "canReply", "replyLabel", "progress": null or { "status", "value":
        /// 0 to 1 or null, "label" }, "alert": goes up with news }].
        #[qproperty(QString, items)]
        /// They wait out of sight: the PC is locked or on Do Not Disturb, pop-ups
        /// are paused, or a full-screen app is in front.
        #[qproperty(bool, held)]
        /// Goes up each time the keyboard is to go to them.
        #[qproperty(i32, asked)]
        /// Why this system can't have them: "" when it can, "layer" or "mac".
        #[qproperty(QString, why_not, cxx_name = "whyNot")]
        /// In the top right corner of the screen, else the bottom right one.
        #[qproperty(bool, at_top, cxx_name = "atTop")]
        /// The desktop says when an app is full screen, so they wait then.
        #[qproperty(bool, tells_full_screen, cxx_name = "tellsFullScreen")]
        type OwnPopups = super::OwnPopupsRust;
    }

    impl cxx_qt::Threading for OwnPopups {}
    impl cxx_qt::Initialize for OwnPopups {}

    unsafe extern "RustQt" {
        /// Opens the notification, as a click on the system's pop-up does.
        #[qinvokable]
        fn open(self: &OwnPopups, id: &QString);
        /// Runs one of its actions ("copy_otp" copies the code).
        #[qinvokable]
        fn act(self: &OwnPopups, id: &QString, action: &QString);
        /// Answers it. False: its notification is gone, and nothing was sent.
        #[qinvokable]
        fn reply(self: &OwnPopups, id: &QString, text: &QString) -> bool;
        /// Dismisses the notification, on the phone too.
        #[qinvokable]
        fn dismiss(self: &OwnPopups, id: &QString);
        /// Dismisses all of them, on the phones too, with Undo in the feed.
        #[qinvokable]
        #[cxx_name = "clearAll"]
        fn clear_all(self: &OwnPopups);
        /// Its time is up: it goes, the notification stays.
        #[qinvokable]
        #[cxx_name = "timeUp"]
        fn time_up(self: &OwnPopups, id: &QString);
        #[qinvokable]
        fn refresh(self: Pin<&mut OwnPopups>);
    }
}

#[derive(Default)]
pub struct OwnPopupsRust {
    items: QString,
    held: bool,
    asked: i32,
    why_not: QString,
    at_top: bool,
    tells_full_screen: bool,
}

impl cxx_qt::Initialize for qobject::OwnPopups {
    fn initialize(mut self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("OwnPopups");
        self.as_mut().set_why_not(QString::from(own_popups::why_not()));
        self.as_mut().set_at_top(own_popups::at_top());
        self.as_mut().set_tells_full_screen(crate::platform::quiet::tells_full_screen());
        super::subscribe(self.qt_thread(), Changes::OWN_POPUPS, Self::refresh);
        self.as_mut().refresh();
    }
}

fn tell(id: &QString, event: OwnPopupEvent) {
    if let Ok(id) = String::from(id).parse() {
        on_own_popup(id, event);
    }
}

impl qobject::OwnPopups {
    pub fn refresh(mut self: Pin<&mut Self>) {
        // Before the pop-ups, so a new one never shows for a moment.
        self.as_mut().set_held(own_popups::held());
        self.as_mut().set_items(QString::from(&own_popups::json()));
        self.as_mut().set_asked(own_popups::asked());
    }

    pub fn open(&self, id: &QString) {
        tell(id, OwnPopupEvent::Opened);
    }

    pub fn act(&self, id: &QString, action: &QString) {
        tell(id, OwnPopupEvent::Action(String::from(action)));
    }

    pub fn reply(&self, id: &QString, text: &QString) -> bool {
        String::from(id).parse().is_ok_and(|id| on_own_popup(id, OwnPopupEvent::Reply(String::from(text))))
    }

    pub fn dismiss(&self, id: &QString) {
        tell(id, OwnPopupEvent::Dismissed);
    }

    pub fn clear_all(&self) {
        clear_own_popups();
    }

    pub fn time_up(&self, id: &QString) {
        if let Ok(id) = String::from(id).parse() {
            own_popups::time_up(id);
        }
    }
}
