// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Declares a tray action setting: its choices as saved in settings.json (the first
/// is the default, which keeps how the tray behaved before #657), a parser that
/// falls back to the default, and the live value the tray reads (the runtime
/// settings' field named like the getter).
macro_rules! tray_action {
    ($(#[$doc:meta])* $name:ident, $get:ident, $set:ident, $default:ident, $normalize:ident,
     [$($variant:ident = $key:literal),+ $(,)?]) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[repr(u8)]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            const ALL: &[Self] = &[$(Self::$variant),+];

            fn key(self) -> &'static str {
                match self {
                    $(Self::$variant => $key),+
                }
            }

            fn parse(value: &str) -> Self {
                let value = value.trim();
                Self::ALL.iter().copied().find(|a| a.key().eq_ignore_ascii_case(value)).unwrap_or(Self::ALL[0])
            }
        }

        pub(super) fn $default() -> String {
            $name::ALL[0].key().to_owned()
        }

        pub fn $normalize(value: &str) -> String {
            $name::parse(value).key().to_owned()
        }

        #[cfg_attr(target_os = "macos", allow(dead_code))]
        pub fn $get() -> $name {
            read_runtime(|s| $name::parse(&s.$get))
        }

        fn $set(value: &str) -> $name {
            let action = $name::parse(value);
            change_runtime(|s| s.$get = action.key().to_owned());
            action
        }
    };
}

/// What a click on the tray icon can do (#657, #914), as saved in settings.json.
/// Left-click, double-click, middle-click and middle double-click each pick one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum TrayClickAction {
    /// Open the main window.
    Open,
    /// Show the main window, or hide it when it's showing (#992).
    ToggleWindow,
    /// Open the main window with the Command palette (#992).
    CommandPalette,
    /// Show or hide the Now playing flyout (#827).
    Flyout,
    /// Show or hide the File Shelf.
    Shelf,
    /// Open NectarLink with the Send files picker.
    SendFiles,
    /// Show the phone's screen.
    Mirror,
    /// The tray icon's menu, as a right-click shows it. Windows only.
    Menu,
    /// Play or pause what's playing.
    PlayPause,
    /// The previous track of what's playing (#1100).
    Previous,
    /// The next track of what's playing (#1100).
    Next,
    /// Back or forward in what's playing, by [`skip_seconds`] (#1830).
    SkipBack,
    SkipForward,
    /// Bring up the app that's playing: a player on this PC opens or comes to
    /// the front where the system allows it; otherwise Now playing opens (#1100).
    PlayerApp,
    /// Open the main window on one of its pages (#992).
    PageMessages,
    PageCalls,
    PageNotifications,
    PagePhotos,
    PageApps,
    PageDeck,
    None,
}

impl TrayClickAction {
    pub(super) const ALL: &[Self] = &[
        Self::Open,
        Self::ToggleWindow,
        Self::CommandPalette,
        Self::Flyout,
        Self::Shelf,
        Self::SendFiles,
        Self::Mirror,
        Self::Menu,
        Self::PlayPause,
        Self::Previous,
        Self::Next,
        Self::SkipBack,
        Self::SkipForward,
        Self::PlayerApp,
        Self::PageMessages,
        Self::PageCalls,
        Self::PageNotifications,
        Self::PagePhotos,
        Self::PageApps,
        Self::PageDeck,
        Self::None,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::ToggleWindow => "toggle_window",
            Self::CommandPalette => "command_palette",
            Self::Flyout => "flyout",
            Self::Shelf => "shelf",
            Self::SendFiles => "send_files",
            Self::Mirror => "mirror",
            Self::Menu => "menu",
            Self::PlayPause => "play_pause",
            Self::Previous => "previous",
            Self::Next => "next",
            Self::SkipBack => "skip_back",
            Self::SkipForward => "skip_forward",
            Self::PlayerApp => "player_app",
            Self::PageMessages => "page:messages",
            Self::PageCalls => "page:calls",
            Self::PageNotifications => "page:notifications",
            Self::PagePhotos => "page:photos",
            Self::PageApps => "page:apps",
            Self::PageDeck => "page:deck",
            Self::None => "none",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        Self::ALL.iter().copied().find(|a| a.key().eq_ignore_ascii_case(value))
    }

    /// The main window's page this action opens, as `AppController.currentPage` names it.
    pub fn page(self) -> Option<&'static str> {
        match self {
            Self::PageMessages => Some("messages"),
            Self::PageCalls => Some("calls"),
            Self::PageNotifications => Some("notifications"),
            Self::PagePhotos => Some("photos"),
            Self::PageApps => Some("apps"),
            Self::PageDeck => Some("deck"),
            _ => None,
        }
    }
}

/// How far Skip back and Skip forward can go, in seconds (#1830).
pub const SKIP_SECONDS: [u16; 4] = [5, 10, 15, 30];

pub(super) fn default_skip_seconds() -> u16 {
    10
}

/// `seconds` if it's one of [`SKIP_SECONDS`], else the default.
pub fn normalize_skip_seconds(seconds: u16) -> u16 {
    if SKIP_SECONDS.contains(&seconds) { seconds } else { default_skip_seconds() }
}

/// How far a skip goes now, in seconds.
pub fn skip_seconds() -> u16 {
    read_runtime(|s| s.skip_seconds)
}

pub fn set_skip_seconds(seconds: u16) {
    change_runtime(|s| s.skip_seconds = normalize_skip_seconds(seconds));
}

/// Declares one tray click setting: its default (what that click did before
/// #914), a parser that falls back to it, and the live value the tray reads
/// (the runtime settings' field named like the getter).
macro_rules! tray_click {
    ($(#[$doc:meta])* $get:ident, $set:ident, $default:ident, $normalize:ident, $fallback:expr) => {
        pub(super) fn $default() -> String {
            $fallback.key().to_owned()
        }

        pub fn $normalize(value: &str) -> String {
            TrayClickAction::parse(value).unwrap_or($fallback).key().to_owned()
        }

        $(#[$doc])*
        #[cfg_attr(target_os = "macos", allow(dead_code))]
        pub fn $get() -> TrayClickAction {
            read_runtime(|s| TrayClickAction::parse(&s.$get)).unwrap_or($fallback)
        }

        pub fn $set(value: &str) {
            let action = TrayClickAction::parse(value).unwrap_or($fallback);
            change_runtime(|s| s.$get = action.key().to_owned());
        }
    };
}

tray_click!(
    /// What a left-click on the tray icon does.
    tray_left_click,
    set_tray_left_click,
    default_tray_left_click,
    normalize_tray_left_click,
    TrayClickAction::Open
);
tray_click!(
    /// What a double-click on the tray icon does.
    tray_double_click,
    set_tray_double_click,
    default_tray_double_click,
    normalize_tray_double_click,
    TrayClickAction::Open
);
tray_click!(
    /// What a middle-click on the tray icon does.
    tray_middle_click,
    set_tray_middle_click,
    default_tray_middle_click,
    normalize_tray_middle_click,
    TrayClickAction::None
);
tray_click!(
    /// What a middle double-click on the tray icon does. Nothing by default,
    /// which keeps a middle-click from waiting to see if a second follows.
    tray_middle_double_click,
    set_tray_middle_double_click,
    default_tray_middle_double_click,
    normalize_tray_middle_double_click,
    TrayClickAction::None
);

tray_click!(
    /// What a left-click on the media tray icon does (#1100).
    media_tray_left_click,
    set_media_tray_left_click,
    default_media_tray_left_click,
    normalize_media_tray_left_click,
    TrayClickAction::PlayPause
);
tray_click!(
    /// What a double-click on the media tray icon does. The same as its click,
    /// so one click never waits for a second.
    media_tray_double_click,
    set_media_tray_double_click,
    default_media_tray_double_click,
    normalize_media_tray_double_click,
    TrayClickAction::PlayPause
);
tray_click!(
    /// What a middle-click on the media tray icon does.
    media_tray_middle_click,
    set_media_tray_middle_click,
    default_media_tray_middle_click,
    normalize_media_tray_middle_click,
    TrayClickAction::Next
);
tray_click!(
    /// What a middle double-click on the media tray icon does: the previous
    /// track (#1100), so a middle-click waits a moment before it skips ahead.
    media_tray_middle_double_click,
    set_media_tray_middle_double_click,
    default_media_tray_middle_double_click,
    normalize_media_tray_middle_double_click,
    TrayClickAction::Previous
);

/// The double-click setting for a settings file from before it existed: a
/// double-click opened NectarLink when a left-click did, and added nothing
/// when a left-click showed Now playing. "none" keeps that, and keeps one
/// click on the flyout from waiting to see if a second follows.
pub(super) fn legacy_tray_double_click(left: &str) -> String {
    if TrayClickAction::parse(left) == Some(TrayClickAction::Flyout) {
        TrayClickAction::None.key().to_owned()
    } else {
        default_tray_double_click()
    }
}

tray_action!(
    /// What scrolling over the tray icon does.
    TrayWheelAction,
    tray_wheel,
    store_tray_wheel,
    default_tray_wheel,
    normalize_tray_wheel,
    [None = "none", Volume = "volume"]
);
tray_action!(
    /// What resting the pointer on the tray icon does.
    TrayHoverAction,
    tray_hover,
    store_tray_hover,
    default_tray_hover,
    normalize_tray_hover,
    [Off = "off", Flyout = "flyout"]
);

tray_action!(
    /// What scrolling over the media tray icon does (#1854): nothing, or skip in
    /// the track by [`skip_seconds`].
    MediaTrayWheelAction,
    media_tray_wheel,
    store_media_tray_wheel,
    default_media_tray_wheel,
    normalize_media_tray_wheel,
    [None = "none", Skip = "skip"]
);

pub fn set_media_tray_wheel(action: &str) {
    store_media_tray_wheel(action);
}

pub fn set_tray_wheel(action: &str) {
    let on = store_tray_wheel(action) == TrayWheelAction::Volume;
    crate::platform::tray::set_wheel_enabled(on);
}

pub fn set_tray_hover(action: &str) {
    let on = store_tray_hover(action) == TrayHoverAction::Flyout;
    crate::platform::tray::set_hover_flyout(on);
}

/// What resting the pointer on the media tray icon does (#1241): the main
/// icon's choices, with Now playing by default, as it did before it had a
/// setting (#1067). Kept apart from the main icon's, which is off by default.
pub(super) fn parse_media_tray_hover(value: &str) -> TrayHoverAction {
    let value = value.trim();
    TrayHoverAction::ALL
        .iter()
        .copied()
        .find(|a| a.key().eq_ignore_ascii_case(value))
        .unwrap_or(TrayHoverAction::Flyout)
}

pub(super) fn default_media_tray_hover() -> String {
    TrayHoverAction::Flyout.key().to_owned()
}

pub fn normalize_media_tray_hover(value: &str) -> String {
    parse_media_tray_hover(value).key().to_owned()
}

/// What resting the pointer on the media tray icon does now.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub fn media_tray_hover() -> TrayHoverAction {
    read_runtime(|s| parse_media_tray_hover(&s.media_tray_hover))
}

/// Sets what resting the pointer on the media tray icon does; the icon
/// follows at once.
pub fn set_media_tray_hover(action: &str) {
    let action = parse_media_tray_hover(action);
    let was = change_runtime(|s| std::mem::replace(&mut s.media_tray_hover, action.key().to_owned()));
    if parse_media_tray_hover(&was) != action {
        crate::bridge::app::media_tray_settings_changed();
    }
}

/// Whether the media tray icon (#911) is on.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn media_tray() -> bool {
    read_runtime(|s| s.media_tray)
}

/// Whether the media tray icon stays when nothing plays.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn media_tray_keep() -> bool {
    read_runtime(|s| s.media_tray_keep)
}

/// Turns the media tray icon on or off, and whether it stays when nothing
/// plays; the icon follows at once.
pub fn set_media_tray(on: bool, keep: bool) {
    let was = change_runtime(|s| {
        (std::mem::replace(&mut s.media_tray, on), std::mem::replace(&mut s.media_tray_keep, keep))
    });
    if was != (on, keep) {
        crate::bridge::app::media_tray_settings_changed();
    }
}

/// Whether NectarLink's system tray (or menu bar) icon is hidden (#1514).
#[allow(dead_code)]
pub fn hide_tray_icon() -> bool {
    read_runtime(|s| s.hide_tray_icon)
}

/// Shows or hides NectarLink's system tray (or menu bar) icon at once (#1514).
pub fn set_hide_tray_icon(hidden: bool) {
    change_runtime(|s| s.hide_tray_icon = hidden);
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    crate::platform::tray::set_hidden(hidden);
}
