// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `Preferences` and `DeckController`: the app's look, behavior and PC-owned Deck.

#![allow(clippy::too_many_arguments)]

use crate::i18n::tr;
use std::{path::PathBuf, pin::Pin};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QUrl};

use crate::{
    core_host, home_layout,
    settings::{ColorMode, RecordingFormat, Settings, Theme},
};

pub use super::deck::DeckControllerRust;

mod codecs;
mod folders;
mod init;
mod saving;
mod transfer;

use codecs::*;
use folders::*;
use saving::*;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// "bloom", "hive", "glass", "graphite" or "fluent".
        #[qproperty(QString, theme)]
        /// Bloom colors: "wallpaper", or a preset: "honey", "sage", "lavender"
        /// or "ocean".
        #[qproperty(QString, seed)]
        /// "system", "light" or "dark".
        #[qproperty(QString, color_mode)]
        /// Pure #000000 OLED black surfaces in dark mode.
        #[qproperty(bool, amoled)]
        /// Mica behind the window.
        #[qproperty(bool, backdrop)]
        /// Fluent's backdrop: "mica", "mica_alt", "acrylic" or "none".
        #[qproperty(QString, fluent_backdrop, cxx_name = "fluentBackdrop")]
        /// Hive's comb breathes and pulses.
        #[qproperty(bool, comb_motion)]
        /// Animations step at the screen's own refresh rate.
        #[qproperty(bool, smooth_motion)]
        /// The desktop draws the main window's title bar on Linux.
        #[qproperty(bool, system_title_bar)]
        /// What setup turned off for the first phone that pairs, with commas between.
        #[qproperty(QString, first_phone_off, cxx_name = "firstPhoneOff")]
        #[qproperty(bool, close_to_tray)]
        /// The user has said what closing the window does; the first close
        /// asks until then (#814).
        #[qproperty(bool, close_choice_made)]
        /// Hide NectarLink's system tray (or menu bar) icon (#1514).
        #[qproperty(bool, hide_tray_icon, cxx_name = "hideTrayIcon")]
        /// The tray icon in one colour, matching the taskbar.
        #[qproperty(bool, tray_one_colour, cxx_name = "trayOneColour")]
        /// What left-clicking the tray icon does (a `TrayClickAction` key).
        #[qproperty(QString, tray_left_click, cxx_name = "trayLeftClick")]
        /// What double-clicking the tray icon does (a `TrayClickAction` key).
        #[qproperty(QString, tray_double_click, cxx_name = "trayDoubleClick")]
        /// What middle-clicking the tray icon does (a `TrayClickAction` key).
        #[qproperty(QString, tray_middle_click, cxx_name = "trayMiddleClick")]
        /// What a middle double-click on the tray icon does (a `TrayClickAction` key).
        #[qproperty(QString, tray_middle_double_click, cxx_name = "trayMiddleDoubleClick")]
        /// What scrolling over the tray icon does: "none" or "volume".
        #[qproperty(QString, tray_wheel, cxx_name = "trayWheel")]
        /// What hovering over the tray icon does: "off" or "flyout".
        #[qproperty(QString, tray_hover, cxx_name = "trayHover")]
        /// A second tray icon for what's playing (#911), Windows and Linux.
        #[qproperty(bool, media_tray, cxx_name = "mediaTray")]
        /// The media tray icon stays when nothing plays.
        #[qproperty(bool, media_tray_keep, cxx_name = "mediaTrayKeep")]
        /// What hovering over the media tray icon does: "flyout" or "off" (#1241).
        #[qproperty(QString, media_tray_hover, cxx_name = "mediaTrayHover")]
        /// What scrolling over the media tray icon does: "none" or "skip" (#1854).
        #[qproperty(QString, media_tray_wheel, cxx_name = "mediaTrayWheel")]
        /// What left-clicking the media tray icon does (a `TrayClickAction` key, #1100).
        #[qproperty(QString, media_tray_left_click, cxx_name = "mediaTrayLeftClick")]
        /// What double-clicking the media tray icon does (a `TrayClickAction` key).
        #[qproperty(QString, media_tray_double_click, cxx_name = "mediaTrayDoubleClick")]
        /// What middle-clicking the media tray icon does (a `TrayClickAction` key).
        #[qproperty(QString, media_tray_middle_click, cxx_name = "mediaTrayMiddleClick")]
        /// What a middle double-click on the media tray icon does (a `TrayClickAction` key).
        #[qproperty(QString, media_tray_middle_double_click, cxx_name = "mediaTrayMiddleDoubleClick")]
        /// How far Skip back and Skip forward go, in seconds: 5, 10, 15 or 30 (#1830).
        #[qproperty(i32, skip_seconds, cxx_name = "skipSeconds")]
        /// Log more (the USB cable, the connection, the call's sound).
        #[qproperty(bool, detailed_log, cxx_name = "detailedLog")]
        /// Use this computer's own contacts (the Mac's Contacts) as well as the phone's.
        #[qproperty(bool, local_contacts_system, cxx_name = "localContactsSystem")]
        /// Send what's copied on this PC to connected phones.
        #[qproperty(bool, auto_clipboard)]
        /// Keep the last 50 synced clips in encrypted local history.
        #[qproperty(bool, clipboard_history)]
        /// Move an item already in clipboard history to the top when copied again (#1293).
        #[qproperty(bool, clipboard_move_to_top, cxx_name = "clipboardMoveToTop")]
        /// How long clipboard items keep trying to send to offline devices (#1300).
        #[qproperty(QString, offline_clipboard_retry, cxx_name = "offlineClipboardRetry")]
        /// Suggest context chips (Open, Open in Maps, Call, Track, Email) for copied text.
        #[qproperty(bool, suggest_clipboard_actions)]
        /// Copy one-time codes from phone notifications and SMS automatically.
        #[qproperty(bool, auto_copy_otp)]
        /// Open a text or call notification clicked in the app's list in Messages or Calls.
        #[qproperty(bool, open_notifications_in_app, cxx_name = "openNotificationsInApp")]
        /// Show the count of unread texts and missed calls on the app's icons.
        #[qproperty(bool, app_icon_badge, cxx_name = "appIconBadge")]
        /// Take an automatically copied code off the clipboard after 45 seconds.
        #[qproperty(bool, clear_copied_otp, cxx_name = "clearCopiedOtp")]
        /// Mark a text conversation read on the phone when it's read here.
        #[qproperty(bool, mark_read_on_phone)]
        /// Show mirrored chat-app conversations (WhatsApp, Telegram, etc.) in Messages (#865).
        #[qproperty(bool, show_chat_apps_in_messages)]
        /// What PC media does during a phone call (#1090): "pause", "lower" or "nothing".
        #[qproperty(QString, call_media, cxx_name = "callMedia")]
        /// Leave PC media alone while a call rings that the phone keeps quiet (#1090).
        #[qproperty(bool, call_media_skip_quiet, cxx_name = "callMediaSkipQuiet")]
        /// Play one at a time: Play in NectarLink pauses the other players (#867).
        #[qproperty(bool, exclusive_playback, cxx_name = "exclusivePlayback")]
        /// What's playing as the Discord status (#925).
        #[qproperty(bool, discord_presence, cxx_name = "discordPresence")]
        /// The song's cover in that status, looked up online.
        #[qproperty(bool, discord_cover, cxx_name = "discordCover")]
        /// Mute this PC while a phone plays its sound (#1082): Stream PC audio
        /// to phone, Play on phone or Sound on phone.
        #[qproperty(bool, mute_while_watched, cxx_name = "muteWhileWatched")]
        #[qproperty(bool, boost_phone_speaker, cxx_name = "boostPhoneSpeaker")]
        #[qproperty(i32, pc_screen_resolution)]
        #[qproperty(i32, pc_screen_fps, cxx_name = "pcScreenFps")]
        #[qproperty(bool, extra_monitor_follows, cxx_name = "extraMonitorFollows")]
        /// This PC's name on other devices, or "" for its hostname (#648).
        #[qproperty(QString, own_name, cxx_name = "ownName")]
        /// The app's language: "" for the system's, "en", "zh_CN".
        #[qproperty(QString, language)]
        /// How the app is laid out in Arabic and Persian (#1696): "" as the
        /// language reads, or "ltr".
        #[qproperty(QString, layout_direction, cxx_name = "layoutDirection")]
        /// The language the app shows: `language`, or the system's when that's
        /// "". Set by the app, for QML to follow a language switch.
        #[qproperty(QString, ui_language, cxx_name = "uiLanguage")]
        /// What Now playing's right-hand time shows: "remaining", "total" or "both" (#658).
        #[qproperty(QString, media_time)]
        /// Now playing's view: "player" or "list" (#869).
        #[qproperty(QString, media_view, cxx_name = "mediaView")]
        /// Now playing's default layout: "compact", "controls" or "full" (#1106).
        #[qproperty(QString, media_layout, cxx_name = "mediaLayout")]
        /// Show the Open app button in Now playing's header (#1105).
        #[qproperty(bool, media_show_open_app, cxx_name = "mediaShowOpenApp")]
        /// Put the active player at the bottom of the all-players list (#1109).
        #[qproperty(bool, media_active_at_bottom, cxx_name = "mediaActiveAtBottom")]
        /// Plain Now playing: the app's colours, no artwork glow (#909).
        #[qproperty(bool, media_solid_colour, cxx_name = "mediaSolidColour")]
        /// The order of this PC's player buttons: "auto", "alphabetical" or "custom" (#910).
        #[qproperty(QString, media_player_order, cxx_name = "mediaPlayerOrder")]
        /// The custom order, as a JSON array of player IDs (#910).
        #[qproperty(QString, media_player_custom_order, cxx_name = "mediaPlayerCustomOrder")]
        /// How Settings is laid out (#813): "sidebar" or "one_page".
        #[qproperty(QString, settings_layout, cxx_name = "settingsLayout")]
        /// An update armed the one-time offer to try the one-page Settings.
        #[qproperty(bool, settings_layout_offer, cxx_name = "settingsLayoutOffer")]
        /// Quiet phone notification pop-ups on the PC while the phone is in Do Not Disturb.
        #[qproperty(QString, notification_media, cxx_name = "notificationMedia")]
        /// How long NectarLink's own pop-ups stay: 15 or 60 seconds, or 0 until closed.
        #[qproperty(i32, own_popup_seconds, cxx_name = "ownPopupSeconds")]
        #[qproperty(bool, sync_dnd)]
        /// Wherever this PC types on the phone, Enter sends and Shift+Enter or
        /// Ctrl+Enter makes a new line.
        #[qproperty(bool, enter_sends)]
        /// Whether a mirroring window asked if Enter should send, or the
        /// setting was changed by hand.
        #[qproperty(bool, enter_sends_asked)]
        /// In mirroring and app windows, right-click is a long press instead of Back.
        #[qproperty(bool, right_click_long_press)]
        /// In mirroring and app windows, the mouse is a mouse to the phone's
        /// apps instead of a finger, where the phone takes one (#1856).
        #[qproperty(bool, mirror_mouse)]
        /// Apps offers the desktop of a phone that shows it in a window.
        #[qproperty(bool, phone_desktop)]
        /// No floating toolbar in mirroring and app windows.
        #[qproperty(bool, hide_mirror_toolbar)]
        /// Where that toolbar sits: dragged to a corner of the window.
        #[qproperty(bool, mirror_toolbar_bottom)]
        #[qproperty(bool, mirror_toolbar_left)]
        #[qproperty(bool, mirror_toolbar_outside)]
        /// How that toolbar lays out its buttons: "top", "side" or "compact" (#729).
        #[qproperty(QString, mirror_toolbar_layout, cxx_name = "mirrorToolbarLayout")]
        /// No pop-ups for phone notifications while this PC is locked.
        #[qproperty(bool, quiet_when_locked)]
        #[qproperty(bool, hold_when_locked)]
        #[qproperty(bool, notification_sound)]
        /// Paired phones in Explorer's "Send to" menu.
        #[qproperty(bool, send_to_menu)]
        /// Start when the user signs in.
        #[qproperty(bool, start_with_windows)]
        /// Check for updates on their own.
        #[qproperty(bool, auto_update)]
        /// Install a newer release by itself at a quiet moment.
        #[qproperty(bool, install_updates)]
        /// Send the anonymous daily count.
        #[qproperty(bool, daily_count)]
        /// The update channel: "stable" or "nightly" (the build's own when unset).
        #[qproperty(QString, update_channel)]
        /// Whether the channel is this PC's, for every account on it (Windows'
        /// update task installs for all of them).
        #[qproperty(bool, update_channel_shared)]
        /// Tell when a phone's battery is low, or full.
        #[qproperty(bool, battery_alerts)]
        /// Notify on this PC when a connected phone disconnects (#1245).
        #[qproperty(bool, disconnect_alerts)]
        /// Charge level threshold for full battery alerts (e.g. 100 or 80 for protect battery mode).
        #[qproperty(i32, battery_full_threshold)]
        /// The battery level that counts as low, in percent.
        #[qproperty(i32, battery_low_threshold)]
        /// How much of a phone's sound is held before it plays, in ms.
        #[qproperty(i32, phone_sound_buffer_ms)]
        /// Goes up when an app is pinned or unpinned, hidden or shown again, or
        /// turned-off apps are hidden or shown, so Apps reads them again.
        #[qproperty(i32, pins_revision, cxx_name = "pinsRevision")]
        /// The devices pinned to the sidebar (#873): a JSON list of device
        /// IDs, in the user's order. Changed with `setRailPinned` and
        /// `moveRailDevice`.
        #[qproperty(QString, rail_devices, cxx_name = "railDevices")]
        /// The movable pages in the sidebar (#1062): a JSON list of page keys,
        /// in the user's order. Changed with `moveRailPage` and
        /// `resetRailPages`.
        #[qproperty(QString, rail_pages, cxx_name = "railPages")]
        /// Whether the sidebar page order differs from the default.
        #[qproperty(bool, rail_pages_custom, cxx_name = "railPagesCustom")]
        /// The movable pages hidden from the sidebar (#1608): a JSON list of
        /// page keys. Changed with `setRailPageHidden`.
        #[qproperty(QString, hidden_rail_pages, cxx_name = "hiddenRailPages")]
        /// How big the app draws, in percent. Takes effect after a restart.
        #[qproperty(i32, ui_scale)]
        /// How big text draws, in percent, on top of `ui_scale` (#733): 100, 112 or 125.
        #[qproperty(i32, text_size, cxx_name = "textSize")]
        /// The app's font (#733): "" for the theme's, "system", or a family name.
        #[qproperty(QString, font_family, cxx_name = "fontFamily")]
        /// How text is drawn (#785): "auto", "sharp" or "smooth".
        #[qproperty(QString, text_rendering, cxx_name = "textRendering")]
        /// Reduce motion (#1605): "system" follows the desktop, "on" or "off".
        #[qproperty(QString, reduce_motion, cxx_name = "reduceMotion")]
        /// What the phone picture on Home shows: "theme", "wallpaper" (each
        /// phone's own) or "custom" (see PhonePicture).
        #[qproperty(QString, phone_picture, cxx_name = "phonePicture")]
        /// Whether Automatic draws text with the system's renderer, for the
        /// language the app shows, on this OS. Set by the app.
        #[qproperty(bool, default_native_text, cxx_name = "defaultNativeText")]
        /// The family of the system's UI font. Set by the app.
        #[qproperty(QString, system_font, cxx_name = "systemFont")]
        /// Folder where voice recordings from phones are saved.
        #[qproperty(QString, recordings_folder)]
        /// Whether `recordings_folder` is the default (`Documents\Nectarlink Recordings`).
        #[qproperty(bool, recordings_folder_is_default)]
        /// "m4a", "mp3", "wav" or "flac".
        #[qproperty(QString, recordings_format)]
        /// The picked ring sound's file name ("" for the default sound).
        #[qproperty(QString, ring_sound_name)]
        /// Whether the picked ring sound is gone, so the default plays.
        #[qproperty(bool, ring_sound_missing)]
        /// Folder where files received from devices are saved now.
        #[qproperty(QString, received_folder)]
        /// Whether no folder was chosen for received files (`Downloads\Nectarlink`).
        #[qproperty(bool, received_folder_is_default)]
        /// The folder chosen for received files can't take files, so they
        /// go to `Downloads\Nectarlink` for now.
        #[qproperty(bool, received_folder_unavailable)]
        /// The folder the phones' folders are mounted in (Linux; empty elsewhere).
        #[qproperty(QString, phones_folder)]
        /// Whether that's `~/Nectarlink`, with no other chosen.
        #[qproperty(bool, phones_folder_is_default)]
        /// The folder chosen for them can't be used, so they're in `~/Nectarlink` for now.
        #[qproperty(bool, phones_folder_unavailable)]
        /// What's missing on this PC for a phone to show there, if something is.
        #[qproperty(QString, phones_folder_needs)]
        /// Timeline retention in days (`0` means keep up to 5,000 entries regardless of age).
        #[qproperty(i32, timeline_retention_days)]
        /// Chat notes on this PC are deleted after this many days (`0`: off,
        /// only the timeline's limits apply).
        #[qproperty(i32, chat_retention_days)]
        /// What's deleted from this PC each time NectarLink starts: "clipboard", "transfers",
        /// "chats", "notifications" and "timeline" with commas between them (`""`: nothing).
        #[qproperty(QString, start_empty)]
        /// Global hotkey for "Take photo with phone" (e.g. `"Ctrl+Alt+C"`).
        #[qproperty(QString, continuity_photo_hotkey)]
        /// Global hotkey for "Scan document with phone" (e.g. `"Ctrl+Alt+D"`).
        #[qproperty(QString, continuity_scan_hotkey)]
        /// Global hotkey for the Command Palette (e.g. `"Ctrl+Alt+Space"`).
        #[qproperty(QString, command_palette_hotkey)]
        /// Global hotkey for the Shelf panel (e.g. `"Ctrl+Alt+S"`).
        #[qproperty(QString, shelf_hotkey)]
        #[qproperty(QString, shelf_controls)]
        #[qproperty(QString, shelf_geometry)]
        /// The global hotkey that types the newest one-time code is on (Windows).
        #[qproperty(bool, type_otp_hotkey_on, cxx_name = "typeOtpHotkeyOn")]
        /// Its keys (e.g. `"Ctrl+Alt+O"`).
        #[qproperty(QString, type_otp_hotkey, cxx_name = "typeOtpHotkey")]
        /// The global hotkeys for the phone beside this PC (`beside_shortcuts`),
        /// empty until set: the mouse to it and back, that side on or off
        /// (Windows), and locking the phone (Windows and Linux).
        #[qproperty(QString, beside_switch_hotkey, cxx_name = "besideSwitchHotkey")]
        #[qproperty(QString, beside_left_hotkey, cxx_name = "besideLeftHotkey")]
        #[qproperty(QString, beside_right_hotkey, cxx_name = "besideRightHotkey")]
        #[qproperty(QString, beside_top_hotkey, cxx_name = "besideTopHotkey")]
        #[qproperty(QString, mouse_stays_hotkey, cxx_name = "mouseStaysHotkey")]
        #[qproperty(QString, lock_phone_hotkey, cxx_name = "lockPhoneHotkey")]
        /// The keys for the phone's own buttons in a mirroring or app window
        /// that has the keyboard (#1857), empty until set. Never global.
        #[qproperty(QString, mirror_back_hotkey, cxx_name = "mirrorBackHotkey")]
        #[qproperty(QString, mirror_home_hotkey, cxx_name = "mirrorHomeHotkey")]
        #[qproperty(QString, mirror_recents_hotkey, cxx_name = "mirrorRecentsHotkey")]
        #[qproperty(QString, mirror_notifications_hotkey, cxx_name = "mirrorNotificationsHotkey")]
        /// The global shortcuts Windows refused because another app has
        /// them, one a line. Not a setting.
        #[qproperty(QString, taken_hotkeys)]
        /// AI agents may use NectarLink (MCP, the CLI, the v2 API). Off by default.
        #[qproperty(bool, agent_access_enabled)]
        /// Every agent is read-only.
        #[qproperty(bool, agent_read_only)]
        /// Opt-in localhost HTTP/JSON + SSE automation API (`127.0.0.1`).
        #[qproperty(bool, local_api_enabled)]
        /// TCP port for the localhost automation API (default `53320`).
        #[qproperty(i32, local_api_port)]
        /// The local API may read the phone's notifications and conversations.
        #[qproperty(bool, local_api_private, cxx_name = "localApiPrivate")]
        /// Path to `<data_dir>/api-token.json` containing the bearer token.
        #[qproperty(QString, local_api_token_path)]
        /// How the API stands: `off`, `starting`, `listening`, `taken` (its port) or `failed`.
        #[qproperty(QString, local_api_state)]
        /// Copy received files (<= 10) to the Windows clipboard as CF_HDROP.
        #[qproperty(bool, clipboard_auto_copy_received_files)]
        /// Open a single file shared from the phone when it arrives.
        #[qproperty(bool, open_shared_files)]
        /// Slide out a floating drop pill when dragging files to the screen edge (Windows).
        #[qproperty(bool, screen_edge_drop)]
        /// Screen edge for the file drop pill (`"left"` or `"right"`).
        #[qproperty(QString, screen_edge_drop_side)]
        #[qproperty(bool, sync_wifi_only)]
        /// How often the PC checks synced folders while files are changing, in seconds (#1335).
        #[qproperty(i32, folder_sync_interval_secs, cxx_name = "folderSyncIntervalSecs")]
        #[qproperty(bool, sync_passwords)]
        /// On Linux, scale copied photos' `image/png` clipboard offer to <= 2048 px (#1352).
        #[qproperty(bool, smaller_copied_photo_png, cxx_name = "smallerCopiedPhotoPng")]
        /// Whether this OS reports which app copied to the clipboard (#1279).
        #[qproperty(bool, clipboard_excluded_apps_supported, cxx_name = "clipboardExcludedAppsSupported")]
        /// Apps kept out of clipboard history and sync (#1279), as JSON `[{ exe, name, icon }]`.
        #[qproperty(QString, clipboard_excluded_apps, cxx_name = "clipboardExcludedApps")]
        #[qproperty(bool, keep_popups_paused, cxx_name = "keepPopupsPaused")]
        /// Use phones' USB debugging for USB features (#439); applies on restart.
        #[qproperty(bool, usb_debugging)]
        /// Reach paired phones over Bluetooth when nothing else does.
        #[qproperty(bool, bluetooth_link)]
        /// How many days notification history is kept: 1, 3, 7 or 30 (#442).
        #[qproperty(i32, notification_history_days)]
        /// The Notifications badge counts everything on the phones, not only what's new (#1104).
        #[qproperty(bool, notification_badge_all, cxx_name = "notificationBadgeAll")]
        #[qproperty(QString, mirror_quality)]
        #[qproperty(i32, mirror_fps, cxx_name = "mirrorFps")]
        /// Send the clipboard to the phone when control moves to it.
        #[qproperty(bool, flow_follow_clipboard)]
        /// Floating Nectar Island pill at the top center of the screen.
        #[qproperty(bool, nectar_island)]
        /// Trigger Nectar Island for phone calls.
        #[qproperty(bool, nectar_island_calls)]
        /// Trigger Nectar Island for file transfers.
        #[qproperty(bool, nectar_island_transfers)]
        /// Trigger Nectar Island for media playback.
        #[qproperty(bool, nectar_island_media)]
        /// Trigger Nectar Island for phone notifications.
        #[qproperty(bool, nectar_island_notifications)]
        /// Which edge of the screen the Island sits on: "top" or "bottom" (#472).
        #[qproperty(QString, nectar_island_edge, cxx_name = "nectarIslandEdge")]
        /// Where the Island sits: "left", "center" or "right" (#472).
        #[qproperty(QString, nectar_island_position, cxx_name = "nectarIslandPosition")]
        /// "dark", or "theme" to follow the app's look (#325).
        #[qproperty(QString, nectar_island_look, cxx_name = "nectarIslandLook")]
        /// The Island also shows this PC's own players (#472).
        #[qproperty(bool, nectar_island_pc_media, cxx_name = "nectarIslandPcMedia")]
        /// The Island keeps out of the way of windows under it (#949).
        #[qproperty(bool, nectar_island_step_aside, cxx_name = "nectarIslandStepAside")]
        /// When the Island shows: "always", "activity" or "brief" (#1310).
        #[qproperty(QString, nectar_island_show, cxx_name = "nectarIslandShow")]
        /// The Island stays the small pill until the pointer rests on it (#1310).
        #[qproperty(bool, nectar_island_small, cxx_name = "nectarIslandSmall")]
        /// How big the Island draws, in percent, on top of `ui_scale` (#785): 85, 100 or 125.
        #[qproperty(i32, nectar_island_size, cxx_name = "nectarIslandSize")]
        /// On a Mac, the Island in the menu bar (on unless the floating pill is).
        #[qproperty(bool, menu_bar_status, cxx_name = "menuBarStatus")]
        /// Stream PC system audio to the connected phone via WASAPI loopback.
        #[qproperty(bool, stream_pc_audio_to_phone)]
        /// Share PC user folders (Downloads, Documents, Desktop, Pictures) with phones.
        #[qproperty(bool, share_pc_storage)]
        /// Forward PC notifications to connected phones (opt-in privacy toggle).
        #[qproperty(bool, forward_pc_notifications_to_phone)]
        /// The devices around this PC's monitors for the mouse to go over to (#107, #1807), as a
        /// JSON array of `{ device, side, monitor, off }`.
        #[qproperty(QString, beside_places, cxx_name = "besidePlaces")]
        /// Hide the PC's cursor while its mouse is on the device beside it (#1329).
        #[qproperty(bool, hide_cursor_on_phone, cxx_name = "hideCursorOnPhone")]
        /// The mouse goes over to no device beside this PC.
        #[qproperty(bool, mouse_stays_here, cxx_name = "mouseStaysHere")]
        /// Per-device options for Beside this PC (#1462), as JSON object keyed by device ID.
        #[qproperty(QString, beside_options, cxx_name = "besideOptions")]
        /// Stay connected over mobile data (LTE/5G) or relay when away from Wi-Fi.
        #[qproperty(bool, away_mode)]
        #[qproperty(QString, network_interface)]
        /// Whether the first-run setup walkthrough has been completed or skipped.
        #[qproperty(bool, walkthrough_completed)]
        /// Current step index (`0..=6`) in the first-run setup walkthrough.
        #[qproperty(i32, walkthrough_step)]
        /// Whether the gentle "What's new" card on Home has been dismissed.
        #[qproperty(bool, whats_new_dismissed)]
        /// The new settings not looked at yet, as JSON `[{ key, section }]` (#656).
        #[qproperty(QString, new_settings, cxx_name = "newSettings")]
        /// Whether the card on Home inviting to try Hive has been answered.
        #[qproperty(bool, hive_invite_dismissed)]
        /// Whether the one-time ask for a star on GitHub has been answered.
        #[qproperty(bool, star_prompt_done)]
        /// Updated without having answered it: ask as soon as the window opens.
        #[qproperty(bool, star_prompt_updated)]
        /// Minutes the window has been in use, up to when a new install is asked.
        #[qproperty(i32, star_prompt_minutes)]
        /// The ask to join Discord ended: joined, or dismissed three times.
        #[qproperty(bool, community_prompt_done)]
        /// An update armed the ask to join Discord.
        #[qproperty(bool, community_prompt_due)]
        /// How many times the ask to join Discord was shown.
        #[qproperty(i32, community_prompt_count)]
        /// JSON array of configured `FolderSyncRule` items.
        #[qproperty(QString, folder_sync_rules_json)]
        /// JSON array of configured `AutomationRule` items.
        #[qproperty(QString, automation_rules_json)]
        /// The global shortcuts as the desktop has them, where it keeps the keys
        /// (Wayland): `{"keys":{"shelf":"Ctrl+Alt+S"},"canChange":true}`, else empty.
        #[qproperty(QString, desktop_shortcuts_json)]
        /// Identifier or name of the monitor where the main window was last placed.
        #[qproperty(QString, window_screen)]
        /// Whether a saved main window `(x, y)` position exists.
        #[qproperty(bool, has_window_position)]
        /// Saved main window X offset relative to the target screen in logical pixels.
        #[qproperty(i32, window_x)]
        /// Saved main window Y offset relative to the target screen in logical pixels.
        #[qproperty(i32, window_y)]
        /// Saved main window normal width in logical pixels.
        #[qproperty(i32, window_width)]
        /// Saved main window normal height in logical pixels.
        #[qproperty(i32, window_height)]
        /// Whether the main window was maximized when last open.
        #[qproperty(bool, window_maximized)]
        /// Whether this OS build supports hiding NectarLink windows from screen capture.
        #[qproperty(bool, hide_from_screen_capture_supported)]
        /// Exclude NectarLink windows, mirrored screens, and popups from screen sharing and screenshots.
        #[qproperty(bool, hide_from_screen_capture)]
        /// Remove cached photo thumbnails and viewer previews as soon as a phone disconnects.
        #[qproperty(bool, clear_photo_thumbnails_on_disconnect)]
        /// Save an iPhone's HEIC photos as JPEG.
        #[qproperty(bool, iphone_photos_as_jpeg)]
        /// Goes up whenever a phone's Home layout changes (#476).
        #[qproperty(i32, home_layout_revision, cxx_name = "homeLayoutRevision")]
        /// The Home being arranged has a change to undo.
        #[qproperty(bool, home_can_undo, cxx_name = "homeCanUndo")]
        /// The Home being arranged has an undone change to redo.
        #[qproperty(bool, home_can_redo, cxx_name = "homeCanRedo")]
        type Preferences = super::PreferencesRust;

        /// Resets the setup walkthrough to step 0 and opens it again.
        #[qinvokable]
        fn restart_walkthrough(self: Pin<&mut Preferences>);
        /// The languages the app speaks besides the system's, as a JSON array of
        /// `{ code, name }`, each named in its own language.
        #[qinvokable]
        fn languages(self: &Preferences) -> QString;
        /// The installed fonts with the letters for the language the app
        /// shows, as a JSON array of family names, sorted (#733): one for
        /// each family, without its style-named faces or slanted ones.
        #[qinvokable]
        #[cxx_name = "fontFamilies"]
        fn font_families(self: &Preferences) -> QString;
        /// The user looked at `section`: its new settings lose their pill (#656).
        #[qinvokable]
        #[cxx_name = "markNewSettingsSeen"]
        fn mark_new_settings_seen(self: Pin<&mut Preferences>, section: &QString);
        /// Answers the one-time offer to try the one-page Settings (#813):
        /// `try_it` switches to it; either way it isn't offered again.
        #[qinvokable]
        #[cxx_name = "answerSettingsLayoutOffer"]
        fn answer_settings_layout_offer(self: Pin<&mut Preferences>, try_it: bool);
        /// This PC's hostname: its name when the user hasn't given it one.
        #[qinvokable]
        #[cxx_name = "hostName"]
        fn host_name(self: &Preferences) -> QString;
        /// Saves the main window's monitor name/identifier, screen-relative position, dimensions, and maximized state.
        #[qinvokable]
        fn save_window_geometry(
            self: Pin<&mut Preferences>,
            screen: &QString,
            has_position: bool,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            maximized: bool,
        );
        #[qinvokable]
        fn save_shelf_controls(self: Pin<&mut Preferences>, controls: &QString);
        /// Saves per-device Beside this PC options (#1462).
        #[qinvokable]
        #[cxx_name = "saveBesideOption"]
        fn save_beside_option(self: Pin<&mut Preferences>, device_id: &QString, options_json: &QString);
        /// Briefly shows where the mouse crosses to that device on screen (#1462).
        #[qinvokable]
        #[cxx_name = "previewBesideZone"]
        fn preview_beside_zone(self: Pin<&mut Preferences>, device_id: &QString);
        /// The monitors as they are now, the edges a device can be put at, and
        /// where the devices are, as JSON (`beside_layout`).
        #[qinvokable]
        #[cxx_name = "besideLayout"]
        fn beside_layout(self: &Preferences) -> QString;
        /// Puts a device at that edge of the monitor with that ID. The device
        /// that has it takes the place this one had, or none.
        #[qinvokable]
        #[cxx_name = "putBeside"]
        fn put_beside(self: Pin<&mut Preferences>, device_id: &QString, monitor: &QString, side: &QString);
        #[qinvokable]
        #[cxx_name = "takeAwayBeside"]
        fn take_away_beside(self: Pin<&mut Preferences>, device_id: &QString);
        /// Leaves the monitor with that ID out: its edges have no devices. Or puts it back in.
        #[qinvokable]
        #[cxx_name = "leaveOutMonitor"]
        fn leave_out_monitor(self: Pin<&mut Preferences>, monitor: &QString, out: bool);
        /// Turns a place that a shortcut turned off on again.
        #[qinvokable]
        #[cxx_name = "turnOnBeside"]
        fn turn_on_beside(self: Pin<&mut Preferences>, device_id: &QString);
        #[qinvokable]
        fn save_shelf_geometry(self: Pin<&mut Preferences>, x: i32, y: i32, width: i32, height: i32);
        /// How many chat notes keeping them `days` days would delete now, to
        /// ask first (`-1` when that can't be read).
        #[qinvokable]
        fn chat_notes_older_than(self: &Preferences, days: i32) -> i32;
        /// OBS Studio's WebSocket port, for `obs:` Deck commands.
        #[qinvokable]
        fn obs_port(self: &Preferences) -> i32;
        /// Whether an OBS password is saved.
        #[qinvokable]
        fn obs_has_password(self: &Preferences) -> bool;
        /// Saves the OBS port and, when `replace_password` is set, the password (empty clears it).
        #[qinvokable]
        fn save_obs(self: Pin<&mut Preferences>, port: i32, password: &QString, replace_password: bool);
        /// Connects to OBS with the saved settings and shows the result as a message.
        #[qinvokable]
        fn test_obs(self: &Preferences);
        /// Use USB debugging as NectarLink started with it, which is what's in
        /// effect until it restarts (#439).
        #[qinvokable]
        #[cxx_name = "usbDebuggingAtStart"]
        fn usb_debugging_at_start(self: &Preferences) -> bool;
        /// Whether the app has a Discord application for the Discord status
        /// (#925); without one its switch stays out of Settings.
        #[qinvokable]
        #[cxx_name = "discordPresenceAvailable"]
        fn discord_presence_available(self: &Preferences) -> bool;

        /// Sets the folder where voice recordings are saved (from a `file:` URL or path).
        #[qinvokable]
        fn choose_recordings_folder(self: Pin<&mut Preferences>, url: &QString);
        /// Resets the recordings folder to `Documents\Nectarlink Recordings`.
        #[qinvokable]
        fn reset_recordings_folder(self: Pin<&mut Preferences>);
        /// Rings this PC with a sound file (from a `file:` URL or path).
        #[qinvokable]
        fn choose_ring_sound(self: Pin<&mut Preferences>, url: &QString);
        /// Rings this PC with the default sound again.
        #[qinvokable]
        fn reset_ring_sound(self: Pin<&mut Preferences>);
        /// Plays the ring sound for a few seconds.
        #[qinvokable]
        fn preview_ring_sound(self: Pin<&mut Preferences>);
        /// Stops the ring sound's preview.
        #[qinvokable]
        fn stop_ring_sound_preview(self: Pin<&mut Preferences>);
        /// The sound file kinds this PC rings with, for the file picker ("*.wav *.mp3").
        #[qinvokable]
        fn ring_sound_patterns(self: &Preferences) -> QString;
        /// Sets the folder where received files are saved (from a `file:` URL or path).
        #[qinvokable]
        fn choose_received_folder(self: Pin<&mut Preferences>, url: &QString);
        /// Saves received files in `Downloads\Nectarlink` again.
        #[qinvokable]
        fn reset_received_folder(self: Pin<&mut Preferences>);
        /// Sets the folder the phones' folders are mounted in (Linux).
        #[qinvokable]
        fn choose_phones_folder(self: Pin<&mut Preferences>, url: &QString);
        /// Mounts them in `~/Nectarlink` again.
        #[qinvokable]
        fn reset_phones_folder(self: Pin<&mut Preferences>);
        /// Adds a folder sync rule between a phone folder and a PC folder.
        #[qinvokable]
        fn add_folder_sync_rule(
            self: Pin<&mut Preferences>,
            device_id: &QString,
            phone_folder: &QString,
            pc_folder: &QString,
            mode: &QString,
            remove_deleted: bool,
            ignore_patterns: &QString,
            include_dotfiles: bool,
        );
        /// Validates newline-separated gitignore patterns, returning a localized
        /// error message or empty string if every pattern is valid.
        #[qinvokable]
        #[cxx_name = "validateIgnorePatterns"]
        fn validate_ignore_patterns(self: &Preferences, patterns: &QString) -> QString;
        /// The local path of a folder the picker chose (a `file:` URL), or empty.
        #[qinvokable]
        #[cxx_name = "localFolder"]
        fn local_folder(self: &Preferences, url: &QString) -> QString;
        /// A folder's `file:` URL, for a folder picker to open in; empty for none.
        #[qinvokable]
        #[cxx_name = "folderUrl"]
        fn folder_url(self: &Preferences, path: &QString) -> QString;
        /// Removes a folder sync rule by ID.
        #[qinvokable]
        fn remove_folder_sync_rule(self: Pin<&mut Preferences>, rule_id: &QString);
        /// Changes a folder sync rule: its folders, direction, deletions, ignore
        /// patterns, and dotfile inclusion (#491, #1489).
        #[qinvokable]
        #[cxx_name = "updateFolderSyncRule"]
        fn update_folder_sync_rule(
            self: Pin<&mut Preferences>,
            rule_id: &QString,
            phone_folder: &QString,
            pc_folder: &QString,
            mode: &QString,
            remove_deleted: bool,
            ignore_patterns: &QString,
            include_dotfiles: bool,
        );
        /// Enables or disables a folder sync rule by ID.
        #[qinvokable]
        fn set_folder_sync_rule_enabled(self: Pin<&mut Preferences>, rule_id: &QString, enabled: bool);
        /// Runs all enabled folder sync rules immediately.
        #[qinvokable]
        fn sync_folders_now(self: Pin<&mut Preferences>);
        /// Settings' synced folders are showing: folder sync goes back to
        /// looking every minute.
        #[qinvokable]
        fn folder_sync_shown(self: &Preferences);
        /// Adds a trigger-action automation rule.
        #[qinvokable]
        fn add_automation_rule(
            self: Pin<&mut Preferences>,
            trigger: &QString,
            action: &QString,
            param: &QString,
        );
        /// Adds the automation rule Settings' editor made, as JSON.
        #[qinvokable]
        fn save_automation_rule(self: Pin<&mut Preferences>, rule: &QString);
        /// Removes an automation rule by ID.
        #[qinvokable]
        fn remove_automation_rule(self: Pin<&mut Preferences>, rule_id: &QString);
        /// Apps currently running with visible windows on this PC, as JSON
        /// `[{ exe, name, icon }]` (#1279); empty on OSes without owner info.
        #[qinvokable]
        #[cxx_name = "runningClipboardApps"]
        fn running_clipboard_apps(self: Pin<&mut Preferences>);
        #[qsignal]
        #[cxx_name = "runningClipboardAppsReady"]
        fn running_clipboard_apps_ready(self: Pin<&mut Preferences>, apps: QString);
        /// Adds an app (executable name, path, or `file:` URL) to the
        /// clipboard exclusion list (#1279).
        #[qinvokable]
        #[cxx_name = "addClipboardExcludedApp"]
        fn add_clipboard_excluded_app(self: Pin<&mut Preferences>, app: &QString);
        /// Removes an app from the clipboard exclusion list by executable name.
        #[qinvokable]
        #[cxx_name = "removeClipboardExcludedApp"]
        fn remove_clipboard_excluded_app(self: Pin<&mut Preferences>, exe: &QString);
        /// Changes an excluded app's mode (`"excluded"` or `"history_only"`, #1279).
        #[qinvokable]
        #[cxx_name = "setClipboardExcludedAppMode"]
        fn set_clipboard_excluded_app_mode(self: Pin<&mut Preferences>, exe: &QString, mode: &QString);
        /// Reads [`desktop_shortcuts_json`] again, as Settings shows it.
        #[qinvokable]
        fn refresh_desktop_shortcuts(self: Pin<&mut Preferences>);
        /// Opens the desktop's own page to change them.
        #[qinvokable]
        fn change_desktop_shortcuts(self: &Preferences);
        /// Whether this PC can tell if someone is using it, which "Lock PC when
        /// phone moves away" needs.
        #[qinvokable]
        fn can_tell_if_used(self: &Preferences) -> bool;
        /// Makes an automation rule run for one phone (its device ID), or for any with "".
        #[qinvokable]
        fn set_automation_rule_device(self: Pin<&mut Preferences>, rule_id: &QString, device: &QString);

        /// Enables or disables an automation rule by ID.
        #[qinvokable]
        fn set_automation_rule_enabled(self: Pin<&mut Preferences>, rule_id: &QString, enabled: bool);
        /// A phone's pinned apps (#477) as a JSON list of package names.
        #[qinvokable]
        #[cxx_name = "pinnedApps"]
        fn pinned_apps(self: &Preferences, device_id: &QString) -> QString;
        /// Pins an app to the top of Apps, or unpins it.
        #[qinvokable]
        #[cxx_name = "setAppPinned"]
        fn set_app_pinned(self: Pin<&mut Preferences>, device_id: &QString, pkg: &QString, on: bool);
        /// Moves a pinned app to where another one is (#1623).
        #[qinvokable]
        #[cxx_name = "movePinnedApp"]
        fn move_pinned_app(self: Pin<&mut Preferences>, device_id: &QString, key: &QString, to: &QString);
        /// Whether every phone has the same pinned apps, in the same order (#1628).
        #[qinvokable]
        #[cxx_name = "pinsAppsEverywhere"]
        fn pins_apps_everywhere(self: &Preferences) -> bool;
        /// Makes the pinned apps the same on every phone, or each phone's own (#1628).
        #[qinvokable]
        #[cxx_name = "setPinsAppsEverywhere"]
        fn set_pins_apps_everywhere(self: Pin<&mut Preferences>, on: bool);
        /// Saves the preferences to a settings file (#1607), from a picker's
        /// `file:` URL, in the background. Says whether it did.
        #[qinvokable]
        #[cxx_name = "exportSettings"]
        fn export_settings(self: &Preferences, url: &QString);
        /// Works out what importing the settings file at a picker's URL would
        /// do, without changing anything (#1607); `settingsFileChecked` has it.
        #[qinvokable]
        #[cxx_name = "checkSettingsFile"]
        fn check_settings_file(self: &Preferences, url: &QString);
        /// What `checkSettingsFile` found for `url`, as JSON `{ ok, error,
        /// applied, changed, skipped, excluded, shortened }`.
        #[qsignal]
        #[cxx_name = "settingsFileChecked"]
        fn settings_file_checked(self: Pin<&mut Preferences>, url: QString, report: QString);
        /// Imports the settings file at a picker's URL (#1607), read in the
        /// background: its valid keys apply, the rest stay as they are. Says
        /// how it went.
        #[qinvokable]
        #[cxx_name = "importSettings"]
        fn import_settings(self: &Preferences, url: &QString);
        /// A phone's apps hidden from Apps (#1606) as a JSON list of app keys.
        #[qinvokable]
        #[cxx_name = "hiddenApps"]
        fn hidden_apps(self: &Preferences, device_id: &QString) -> QString;
        /// Hides an app from Apps, or shows it again (#1606).
        #[qinvokable]
        #[cxx_name = "setAppHidden"]
        fn set_app_hidden(self: Pin<&mut Preferences>, device_id: &QString, key: &QString, on: bool);
        /// Whether hiding an app applies to every phone (#1628).
        #[qinvokable]
        #[cxx_name = "hidesAppsEverywhere"]
        fn hides_apps_everywhere(self: &Preferences) -> bool;
        /// Makes hiding an app apply to every phone, or to each on its own (#1628).
        #[qinvokable]
        #[cxx_name = "setHidesAppsEverywhere"]
        fn set_hides_apps_everywhere(self: Pin<&mut Preferences>, on: bool);
        /// Every phone's groups of apps that open together (#1085), as JSON:
        /// `[{ id, device, name, apps: [app keys] }]`. `pinsRevision` follows them.
        #[qinvokable]
        #[cxx_name = "appGroups"]
        fn app_groups(self: &Preferences) -> QString;
        /// Saves a group on a phone: a new one with `id` empty. `apps` is a
        /// JSON list of app keys. Returns its ID, or nothing if it can't be kept.
        #[qinvokable]
        #[cxx_name = "saveAppGroup"]
        fn save_app_group(
            self: Pin<&mut Preferences>,
            id: &QString,
            device_id: &QString,
            name: &QString,
            apps: &QString,
        ) -> QString;
        #[qinvokable]
        #[cxx_name = "removeAppGroup"]
        fn remove_app_group(self: Pin<&mut Preferences>, id: &QString);
        /// Whether a phone's Apps page leaves out turned-off apps (#1606).
        #[qinvokable]
        #[cxx_name = "hideOffApps"]
        fn hide_off_apps(self: &Preferences, device_id: &QString) -> bool;
        /// Leaves turned-off apps out of a phone's Apps page, or shows them (#1606).
        #[qinvokable]
        #[cxx_name = "setHideOffApps"]
        fn set_hide_off_apps(self: Pin<&mut Preferences>, device_id: &QString, on: bool);
        /// Pins a device to the sidebar (last), or unpins it (#873).
        #[qinvokable]
        #[cxx_name = "setRailPinned"]
        fn set_rail_pinned(self: Pin<&mut Preferences>, device_id: &QString, on: bool);
        /// Moves a pinned device to place `to` in the sidebar.
        #[qinvokable]
        #[cxx_name = "moveRailDevice"]
        fn move_rail_device(self: Pin<&mut Preferences>, device_id: &QString, to: i32);
        /// How many devices can be pinned to the sidebar.
        #[qinvokable]
        #[cxx_name = "maxRailDevices"]
        fn max_rail_devices(self: &Preferences) -> i32;
        /// Moves a sidebar page to place `to` among the movable pages (#1062).
        #[qinvokable]
        #[cxx_name = "moveRailPage"]
        fn move_rail_page(self: Pin<&mut Preferences>, page: &QString, to: i32);
        /// Puts the sidebar pages back in their default order (#1062).
        #[qinvokable]
        #[cxx_name = "resetRailPages"]
        fn reset_rail_pages(self: Pin<&mut Preferences>);
        /// Hides a sidebar page, or shows it again (#1608). Home and Settings
        /// always stay.
        #[qinvokable]
        #[cxx_name = "setRailPageHidden"]
        fn set_rail_page_hidden(self: Pin<&mut Preferences>, page: &QString, hidden: bool);
        /// Sets or clears a custom nickname for a device.
        #[qinvokable]
        fn set_nickname(self: Pin<&mut Preferences>, device_id: &QString, nickname: &QString);

        /// The cards a phone's Home can have, what each can do, and the
        /// default layout, as JSON (#476).
        #[qinvokable]
        #[cxx_name = "homeCatalog"]
        fn home_catalog(self: &Preferences) -> QString;
        /// A phone's Home layout as JSON: its own, else the one every phone
        /// uses, else the default.
        #[qinvokable]
        #[cxx_name = "homeLayout"]
        fn home_layout(self: &Preferences, device_id: &QString) -> QString;
        /// `layout` after `op` (both JSON) without saving anything, for a card
        /// that's picked up; empty when the op changes nothing.
        #[qinvokable]
        #[cxx_name = "previewHomeLayout"]
        fn preview_home_layout(self: &Preferences, layout: &QString, op: &QString) -> QString;
        /// Makes `op` (JSON) on a phone's Home and saves it, as one undo step.
        /// Whether it changed anything.
        #[qinvokable]
        #[cxx_name = "changeHomeLayout"]
        fn change_home_layout(self: Pin<&mut Preferences>, device_id: &QString, op: &QString) -> bool;
        /// Saves a whole layout (JSON, from `previewHomeLayout`) for a phone,
        /// as one undo step: where a picked-up card was dropped.
        #[qinvokable]
        #[cxx_name = "setHomeLayout"]
        fn set_home_layout(self: Pin<&mut Preferences>, device_id: &QString, layout: &QString) -> bool;
        /// Undoes the last change to a phone's Home.
        #[qinvokable]
        #[cxx_name = "undoHomeLayout"]
        fn undo_home_layout(self: Pin<&mut Preferences>, device_id: &QString) -> bool;
        /// Redoes the last undone change to a phone's Home.
        #[qinvokable]
        #[cxx_name = "redoHomeLayout"]
        fn redo_home_layout(self: Pin<&mut Preferences>, device_id: &QString) -> bool;
        /// Puts a phone's Home back to the default, keeping how many columns
        /// it wants, as one undo step.
        #[qinvokable]
        #[cxx_name = "resetHomeLayout"]
        fn reset_home_layout(self: Pin<&mut Preferences>, device_id: &QString) -> bool;
        /// Arranging a phone's Home started: a fresh undo stack.
        #[qinvokable]
        #[cxx_name = "beginHomeEdit"]
        fn begin_home_edit(self: Pin<&mut Preferences>, device_id: &QString);
        /// Arranging a phone's Home ended. Whether it changed anything, which
        /// `revertHomeEdit` can put back.
        #[qinvokable]
        #[cxx_name = "endHomeEdit"]
        fn end_home_edit(self: Pin<&mut Preferences>, device_id: &QString) -> bool;
        /// Puts back the Home from before the last time it was arranged.
        #[qinvokable]
        #[cxx_name = "revertHomeEdit"]
        fn revert_home_edit(self: Pin<&mut Preferences>, device_id: &QString) -> bool;
        /// Makes a phone's Home every phone's; `others` (a JSON list of the
        /// other phones' IDs) drop their own.
        #[qinvokable]
        #[cxx_name = "useHomeLayoutForAll"]
        fn use_home_layout_for_all(self: Pin<&mut Preferences>, device_id: &QString, others: &QString);
        /// Puts every phone's Home back to the default. Whether there was
        /// anything to reset.
        #[qinvokable]
        #[cxx_name = "resetAllHomeLayouts"]
        fn reset_all_home_layouts(self: Pin<&mut Preferences>) -> bool;
        /// Brings back the layouts the last `resetAllHomeLayouts` reset.
        #[qinvokable]
        #[cxx_name = "undoResetAllHomeLayouts"]
        fn undo_reset_all_home_layouts(self: Pin<&mut Preferences>) -> bool;
        /// A switch's change didn't happen (the system refused it) and the
        /// setting is back as it was: `key` names it (`startWithWindows`),
        /// `reason` says why, for the switch to show as it goes back.
        #[qsignal]
        #[cxx_name = "switchFailed"]
        fn switch_failed(self: Pin<&mut Preferences>, key: QString, reason: QString);
        #[qsignal]
        #[cxx_name = "besideZonePreviewRequested"]
        fn beside_zone_preview_requested(self: Pin<&mut Preferences>, device: &QString);
        /// A monitor came, went or moved: what `besideLayout` says now.
        #[qsignal]
        #[cxx_name = "besideLayoutRead"]
        fn beside_layout_read(self: Pin<&mut Preferences>, layout: QString);

        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(QString, pages_json)]
        #[qproperty(QString, tile_states_json)]
        #[qproperty(i32, volume)]
        #[qproperty(bool, muted)]
        /// `-1`: no mic, `0`: live, `1`: muted.
        #[qproperty(i32, mic_state)]
        #[qproperty(bool, playing)]
        type DeckController = super::DeckControllerRust;

        #[qinvokable]
        fn can_screen_off(self: &DeckController) -> bool;
        #[qinvokable]
        fn default_label_for(self: &DeckController, kind: &QString) -> QString;
        #[qinvokable]
        fn default_icon_for(self: &DeckController, kind: &QString) -> QString;
        #[qinvokable]
        fn default_color_for(self: &DeckController, kind: &QString) -> QString;
        #[qinvokable]
        fn add_page(self: Pin<&mut DeckController>, name: &QString) -> QString;
        #[qinvokable]
        fn rename_page(self: Pin<&mut DeckController>, page_id: &QString, name: &QString);
        #[qinvokable]
        fn remove_page(self: Pin<&mut DeckController>, page_id: &QString);
        #[qinvokable]
        fn reset_default(self: Pin<&mut DeckController>);
        #[qinvokable]
        fn move_tile(self: Pin<&mut DeckController>, page_id: &QString, from_index: i32, to_index: i32);
        #[qinvokable]
        fn remove_tile(self: Pin<&mut DeckController>, page_id: &QString, tile_id: &QString);
        #[qinvokable]
        fn save_tile(
            self: Pin<&mut DeckController>,
            page_id: &QString,
            tile_id: &QString,
            label: &QString,
            icon: &QString,
            color: &QString,
            kind: &QString,
            param: &QString,
            ctrl: bool,
            alt: bool,
            shift: bool,
            win_mod: bool,
            image: &QString,
        ) -> QString;
        #[qinvokable]
        fn test_tile(self: Pin<&mut DeckController>, tile_id: &QString);
        #[qinvokable]
        fn url_to_local_path(self: &DeckController, url: &QString) -> QString;
        #[qinvokable]
        fn set_page_active(self: &DeckController, active: bool);
        /// Makes the picture file at `url` a tile picture, off the UI thread
        /// (#490); `image_chosen` follows.
        #[qinvokable]
        fn choose_image(self: Pin<&mut DeckController>, url: &QString);
        #[qinvokable]
        fn image_url(self: &DeckController, id: &QString) -> QString;
        /// A chosen picture is ready: its ID and `file:` URL, or `error`.
        #[qsignal]
        fn image_chosen(self: Pin<&mut DeckController>, id: QString, url: QString, error: QString);
    }

    impl cxx_qt::Threading for Preferences {}
    impl cxx_qt::Initialize for Preferences {}
    impl cxx_qt::Threading for DeckController {}
    impl cxx_qt::Initialize for DeckController {}
}

#[derive(Default)]
pub struct PreferencesRust {
    theme: QString,
    seed: QString,
    color_mode: QString,
    amoled: bool,
    backdrop: bool,
    fluent_backdrop: QString,
    comb_motion: bool,
    smooth_motion: bool,
    system_title_bar: bool,
    first_phone_off: QString,
    close_to_tray: bool,
    close_choice_made: bool,
    hide_tray_icon: bool,
    tray_one_colour: bool,
    tray_left_click: QString,
    tray_double_click: QString,
    tray_middle_click: QString,
    tray_middle_double_click: QString,
    tray_wheel: QString,
    tray_hover: QString,
    media_tray: bool,
    media_tray_keep: bool,
    media_tray_hover: QString,
    media_tray_wheel: QString,
    media_tray_left_click: QString,
    media_tray_double_click: QString,
    media_tray_middle_click: QString,
    media_tray_middle_double_click: QString,
    skip_seconds: i32,
    detailed_log: bool,
    local_contacts_system: bool,
    auto_clipboard: bool,
    clipboard_history: bool,
    clipboard_move_to_top: bool,
    offline_clipboard_retry: QString,
    suggest_clipboard_actions: bool,
    auto_copy_otp: bool,
    open_notifications_in_app: bool,
    app_icon_badge: bool,
    clear_copied_otp: bool,
    mark_read_on_phone: bool,
    show_chat_apps_in_messages: bool,
    call_media: QString,
    call_media_skip_quiet: bool,
    exclusive_playback: bool,
    discord_presence: bool,
    discord_cover: bool,
    mute_while_watched: bool,
    boost_phone_speaker: bool,
    pc_screen_resolution: i32,
    pc_screen_fps: i32,
    extra_monitor_follows: bool,
    own_name: QString,
    language: QString,
    layout_direction: QString,
    ui_language: QString,
    media_time: QString,
    media_view: QString,
    media_layout: QString,
    media_show_open_app: bool,
    media_active_at_bottom: bool,
    media_solid_colour: bool,
    media_player_order: QString,
    media_player_custom_order: QString,
    settings_layout: QString,
    settings_layout_offer: bool,
    settings_layout_offer_done: bool,
    sync_dnd: bool,
    notification_media: QString,
    own_popup_seconds: i32,
    enter_sends: bool,
    enter_sends_asked: bool,
    right_click_long_press: bool,
    mirror_mouse: bool,
    phone_desktop: bool,
    hide_mirror_toolbar: bool,
    mirror_toolbar_bottom: bool,
    mirror_toolbar_left: bool,
    mirror_toolbar_outside: bool,
    mirror_toolbar_layout: QString,
    quiet_when_locked: bool,
    hold_when_locked: bool,
    notification_sound: bool,
    send_to_menu: bool,
    start_with_windows: bool,
    auto_update: bool,
    install_updates: bool,
    daily_count: bool,
    update_channel: QString,
    update_channel_shared: bool,
    battery_alerts: bool,
    disconnect_alerts: bool,
    battery_full_threshold: i32,
    battery_low_threshold: i32,
    phone_sound_buffer_ms: i32,
    pins_revision: i32,
    home_layout_revision: i32,
    home_can_undo: bool,
    home_can_redo: bool,
    /// Undo and redo for the Home being arranged, and whose Home that is.
    home_history: crate::home_layout::History,
    home_history_device: String,
    /// What "Reset Home on all devices" reset, for its Undo.
    home_reset_backup: Option<crate::home_layout::HomeLayouts>,
    rail_devices: QString,
    rail_pages: QString,
    rail_pages_custom: bool,
    hidden_rail_pages: QString,
    ui_scale: i32,
    text_size: i32,
    font_family: QString,
    text_rendering: QString,
    reduce_motion: QString,
    phone_picture: QString,
    default_native_text: bool,
    system_font: QString,
    recordings_folder: QString,
    recordings_folder_is_default: bool,
    recordings_format: QString,
    ring_sound_name: QString,
    ring_sound_missing: bool,
    received_folder: QString,
    received_pick: u64,
    /// The same for the recordings folder.
    recordings_pick: u64,
    received_folder_is_default: bool,
    received_folder_unavailable: bool,
    phones_folder: QString,
    phones_pick: u64,
    phones_folder_is_default: bool,
    phones_folder_unavailable: bool,
    phones_folder_needs: QString,
    timeline_retention_days: i32,
    chat_retention_days: i32,
    start_empty: QString,
    continuity_photo_hotkey: QString,
    continuity_scan_hotkey: QString,
    command_palette_hotkey: QString,
    shelf_hotkey: QString,
    shelf_controls: QString,
    shelf_geometry: QString,
    type_otp_hotkey_on: bool,
    type_otp_hotkey: QString,
    beside_switch_hotkey: QString,
    beside_left_hotkey: QString,
    beside_right_hotkey: QString,
    beside_top_hotkey: QString,
    mouse_stays_hotkey: QString,
    lock_phone_hotkey: QString,
    mirror_back_hotkey: QString,
    mirror_home_hotkey: QString,
    mirror_recents_hotkey: QString,
    mirror_notifications_hotkey: QString,
    taken_hotkeys: QString,
    agent_access_enabled: bool,
    agent_read_only: bool,
    local_api_enabled: bool,
    local_api_port: i32,
    local_api_private: bool,
    local_api_token_path: QString,
    local_api_state: QString,
    clipboard_auto_copy_received_files: bool,
    open_shared_files: bool,
    screen_edge_drop: bool,
    screen_edge_drop_side: QString,
    sync_wifi_only: bool,
    folder_sync_interval_secs: i32,
    sync_passwords: bool,
    smaller_copied_photo_png: bool,
    clipboard_excluded_apps_supported: bool,
    clipboard_excluded_apps: QString,
    keep_popups_paused: bool,
    usb_debugging: bool,
    bluetooth_link: bool,
    notification_history_days: i32,
    notification_badge_all: bool,
    mirror_quality: QString,
    mirror_fps: i32,
    flow_follow_clipboard: bool,
    nectar_island: bool,
    nectar_island_calls: bool,
    nectar_island_transfers: bool,
    nectar_island_media: bool,
    nectar_island_notifications: bool,
    nectar_island_edge: QString,
    nectar_island_position: QString,
    nectar_island_look: QString,
    nectar_island_pc_media: bool,
    nectar_island_step_aside: bool,
    nectar_island_show: QString,
    nectar_island_small: bool,
    nectar_island_size: i32,
    menu_bar_status: bool,
    stream_pc_audio_to_phone: bool,
    share_pc_storage: bool,
    forward_pc_notifications_to_phone: bool,
    beside_places: QString,
    hide_cursor_on_phone: bool,
    mouse_stays_here: bool,
    beside_options: QString,
    away_mode: bool,
    network_interface: QString,
    walkthrough_completed: bool,
    walkthrough_step: i32,
    whats_new_dismissed: bool,
    new_settings: QString,
    seen_new_settings: Vec<String>,
    hive_invite_dismissed: bool,
    star_prompt_done: bool,
    star_prompt_updated: bool,
    star_prompt_minutes: i32,
    community_prompt_done: bool,
    community_prompt_due: bool,
    community_prompt_count: i32,
    /// When the ask to join Discord was last armed (Unix seconds); saved back
    /// as it is. QML doesn't read it, so it isn't a property.
    community_prompt_at: u64,
    folder_sync_rules_json: QString,
    automation_rules_json: QString,
    desktop_shortcuts_json: QString,
    window_screen: QString,
    has_window_position: bool,
    window_x: i32,
    window_y: i32,
    window_width: i32,
    window_height: i32,
    window_maximized: bool,
    hide_from_screen_capture_supported: bool,
    hide_from_screen_capture: bool,
    clear_photo_thumbnails_on_disconnect: bool,
    iphone_photos_as_jpeg: bool,
    /// What the user chose (`start_with_windows` shows the default until then).
    start_choice: Option<bool>,
    /// A value `start_with_windows` is put back to after the system refused
    /// the change: shown and saved, not applied again.
    start_put_back: Option<bool>,
    /// Custom recordings folder if chosen (`None` means default).
    custom_recordings_folder: Option<PathBuf>,
    /// The picked ring sound (`None` means the default sound).
    ring_sound: Option<PathBuf>,
    /// The settings this object last handed to the settings writer (at
    /// first, what it started from): a save hands over what changed since.
    saved_base: Option<Settings>,
}

impl cxx_qt::Initialize for qobject::Preferences {
    fn initialize(mut self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("Preferences");
        // The settings read once at startup, with every save since: not the file again.
        let settings = Settings::clone(&crate::settings::saved(&core_host::host().data_dir));
        self.as_mut().project_settings(settings);

        // Save after any change (connected after loading, so loading doesn't
        // rewrite the file). One settings area at a time, in this order.
        self.as_mut().connect_appearance();
        self.as_mut().connect_tray();
        self.as_mut().connect_logging_and_contacts();
        self.as_mut().connect_clipboard();
        self.as_mut().connect_messages_and_language();
        self.as_mut().connect_media_and_calls();
        self.as_mut().connect_notifications();
        self.as_mut().connect_input_and_mirror_toolbar();
        self.as_mut().connect_interruptions();
        self.as_mut().connect_send_to_and_updates();
        self.as_mut().connect_alerts();
        self.as_mut().connect_text_and_scale();
        self.as_mut().connect_startup_and_recordings();
        self.as_mut().connect_retention();
        self.as_mut().connect_hotkeys();
        self.as_mut().connect_agents_and_local_api();
        self.as_mut().connect_files();
        self.as_mut().connect_mirror_quality();
        self.as_mut().connect_passwords_and_photo_copies();
        self.as_mut().connect_badges_and_popups();
        self.as_mut().connect_next_start();
        self.as_mut().connect_history_and_sync();
        self.as_mut().connect_island();
        self.as_mut().connect_pc_and_phone();
        self.as_mut().connect_prompts();
        self.as_mut().connect_privacy();

        // What the first save is compared with: all of the above.
        let started = self.current_settings();
        self.as_mut().rust_mut().saved_base = Some(started);
        super::subscribe(self.qt_thread(), crate::state::Changes::PREFS, Self::refresh_runtime_flags);
        self.as_mut().refresh_local_api_state();
        #[cfg(any(windows, target_os = "macos"))]
        {
            *PREFERENCES.lock().unwrap_or_else(|e| e.into_inner()) = Some(self.qt_thread());
        }
        // Asking Windows takes a moment: not on this thread.
        let qt = self.qt_thread();
        nectarlink_core::threads::spawn("update-channel-shared", move || {
            let shared = !crate::updater::only_me() && crate::updater::task_installs();
            let _ = qt.queue(move |p| p.set_update_channel_shared(shared));
        });
    }
}

/// Whether `rule` would share a folder with one of `others` that runs, which
/// the user is told.
fn sync_clash(
    rule: &crate::folder_sync::FolderSyncRule,
    others: &[crate::folder_sync::FolderSyncRule],
) -> bool {
    let others = crate::folder_sync::rules_with_a_phone(others.to_vec());
    let clash = crate::folder_sync::first_clash(std::slice::from_ref(rule), &others);
    if let Some(clash) = &clash {
        super::app::show_message(crate::folder_sync::clash_text(clash));
    }
    clash.is_some()
}

/// The Settings object's thread, for what changes a setting from elsewhere.
#[cfg(any(windows, target_os = "macos"))]
static PREFERENCES: std::sync::Mutex<Option<cxx_qt::CxxQtThread<qobject::Preferences>>> =
    std::sync::Mutex::new(None);

/// The devices on `side` ("left", "right" or "top") on or off, from any thread
/// (#1411).
#[cfg(windows)]
pub fn toggle_beside(side: &'static str) {
    let qt = PREFERENCES.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(qt) = qt {
        let _ = qt.queue(move |p| p.toggle_beside_on(side));
    }
}

/// Keeps the mouse on this PC, or lets it go over again, and says which, from any thread.
#[cfg(windows)]
pub fn toggle_mouse_stays() {
    let qt = PREFERENCES.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(qt) = qt {
        let _ = qt.queue(|p| {
            let stays = !*p.mouse_stays_here();
            // Its handler does and saves it.
            p.set_mouse_stays_here(stays);
            crate::beside_shortcuts::tell_whether_it_stays(stays);
        });
    }
}

/// Numbers what's read of the monitors, as it's begun: one that took longer must not take
/// the place of a later one.
struct Reads {
    begun: std::sync::atomic::AtomicU64,
    shown: std::sync::atomic::AtomicU64,
}

static LAYOUTS: Reads = Reads::new();

impl Reads {
    const fn new() -> Self {
        Reads { begun: std::sync::atomic::AtomicU64::new(0), shown: std::sync::atomic::AtomicU64::new(0) }
    }

    fn next(&self) -> u64 {
        self.begun.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1
    }

    /// Whether what the read with this `number` gave is to be shown: it is, then.
    fn is_newest(&self, number: u64) -> bool {
        self.shown.fetch_max(number, std::sync::atomic::Ordering::AcqRel) < number
    }
}

/// Linux doesn't say when a monitor changes. The page listens for it everywhere.
#[cfg(not(any(windows, target_os = "macos")))]
const _: fn(Pin<&mut qobject::Preferences>, QString) = qobject::Preferences::beside_layout_read;

/// Hands **Around your monitors** the monitors as they are now. Not for the window's thread:
/// Windows can take seconds to say.
#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn read_beside_layout() {
    let number = LAYOUTS.next();
    let of = || (crate::settings::beside_places(), crate::settings::beside_left_out());
    let before = of();
    let layout = crate::beside_layout::json(&before.0);
    if let Some(qt) = PREFERENCES.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = qt.queue(move |p| {
            // Something was changed on the page meanwhile, which asked again itself, or a
            // later read was here first.
            if of() == before && LAYOUTS.is_newest(number) {
                p.beside_layout_read(QString::from(&layout));
            }
        });
    }
}

impl qobject::Preferences {
    /// Off when a device is on that side now, on when they're off there. With
    /// none there, the only one moves over, or the last one comes back.
    #[cfg(windows)]
    fn toggle_beside_on(mut self: Pin<&mut Self>, side: &str) {
        let mut places = crate::settings::beside_places();
        let last = crate::beside_shortcuts::device_to_put_beside().map(|d| d.to_string());
        if !crate::beside_layout::toggle(&mut places, side, last) {
            return crate::beside_shortcuts::say_beside_is_off();
        }
        let on: Vec<_> = places.iter().filter(|p| p.side == side && !p.off).cloned().collect();
        self.as_mut().save_places(places);
        // The edge lights up for a moment, as in Settings: it's on.
        if let Some(first) = on.first() {
            self.preview_beside_zone(&QString::from(&first.device));
        }
    }

    fn save_places(self: Pin<&mut Self>, places: Vec<crate::settings::BesidePlace>) {
        let places = crate::settings::normalize_beside_places(places);
        // Its handler uses and saves them.
        self.set_beside_places(QString::from(
            &serde_json::to_string(&places).unwrap_or_else(|_| "[]".into()),
        ));
    }

    pub fn beside_layout(&self) -> QString {
        let number = LAYOUTS.next();
        let layout = crate::beside_layout::json(&crate::settings::beside_places());
        LAYOUTS.is_newest(number);
        QString::from(&layout)
    }

    pub fn put_beside(self: Pin<&mut Self>, device_id: &QString, monitor: &QString, side: &QString) {
        let mut places = crate::settings::beside_places();
        let device = String::from(device_id);
        if crate::beside_layout::put(&mut places, &device, &String::from(monitor), &String::from(side)) {
            crate::settings::set_phone_beside_last(&device);
            self.save_places(places);
        }
    }

    pub fn take_away_beside(self: Pin<&mut Self>, device_id: &QString) {
        let device = String::from(device_id);
        let mut places = crate::settings::beside_places();
        places.retain(|p| p.device != device);
        self.save_places(places);
    }

    pub fn leave_out_monitor(self: Pin<&mut Self>, monitor: &QString, out: bool) {
        let monitor = String::from(monitor);
        let mut left_out = crate::settings::beside_left_out();
        left_out.retain(|id| *id != monitor);
        if out && !monitor.is_empty() {
            left_out.push(monitor);
        }
        crate::settings::set_beside_left_out(left_out);
        self.save();
    }

    pub fn turn_on_beside(self: Pin<&mut Self>, device_id: &QString) {
        let device = String::from(device_id);
        let mut places = crate::settings::beside_places();
        places.iter_mut().filter(|p| p.device == device).for_each(|p| p.off = false);
        self.save_places(places);
    }

    fn refresh_local_api_state(self: Pin<&mut Self>) {
        let state = QString::from(crate::local_api::state().as_str());
        if *self.local_api_state() != state {
            self.set_local_api_state(state);
        }
    }

    fn refresh_runtime_flags(mut self: Pin<&mut Self>) {
        self.as_mut().refresh_local_api_state();
        // The folder for received files may have gone away or come back.
        self.as_mut().show_received_folder();
        self.as_mut().show_phones_folder();
        self.as_mut().refresh_desktop_shortcuts();
        let taken = QString::from(&crate::hotkey_keys::taken().join("\n"));
        if *self.taken_hotkeys() != taken {
            self.as_mut().set_taken_hotkeys(taken);
        }
        let on = crate::pc_audio_stream::speaker_on();
        if *self.stream_pc_audio_to_phone() != on {
            self.as_mut().set_stream_pc_audio_to_phone(on);
        }
        // With the changes still on their way to the file: one the user just
        // made here must not be set back to what the file says.
        let disk = crate::settings::planned(&core_host::host().data_dir);
        let disk_theme = QString::from(disk.theme.name());
        let disk_mode = QString::from(match disk.color_mode {
            ColorMode::System => "system",
            ColorMode::Light => "light",
            ColorMode::Dark => "dark",
        });
        let disk_step = i32::from(disk.walkthrough_step.min(6));
        if *self.theme() != disk_theme {
            self.as_mut().set_theme(disk_theme);
        }
        if *self.color_mode() != disk_mode {
            self.as_mut().set_color_mode(disk_mode);
        }
        if *self.walkthrough_step() != disk_step {
            self.as_mut().set_walkthrough_step(disk_step);
        }
        if *self.walkthrough_completed() != disk.walkthrough_completed {
            self.as_mut().set_walkthrough_completed(disk.walkthrough_completed);
        }
        if *self.whats_new_dismissed() != disk.whats_new_dismissed {
            self.as_mut().set_whats_new_dismissed(disk.whats_new_dismissed);
        }
        // An unpaired device left the sidebar (core_host): show it, and save
        // it here, in order with this object's other saves.
        let rail = rail_devices_json(&crate::settings::rail_devices());
        let unpinned = *self.rail_devices() != rail;
        if unpinned {
            self.as_mut().set_rail_devices(rail);
        }
        // Nor does it start this PC's sound on its own any more.
        if unpinned || disk.pc_audio_phones.len() > crate::settings::pc_audio_phones().len() {
            self.as_mut().save();
        }
        // A device around the monitors was paired again, or unpaired: its handler saves it.
        let places = QString::from(
            &serde_json::to_string(&crate::settings::beside_places()).unwrap_or_else(|_| "[]".into()),
        );
        if *self.beside_places() != places {
            self.as_mut().set_beside_places(places);
        }
        // So did a synced folder's phone.
        let rules = QString::from(
            &serde_json::to_string(&crate::settings::folder_sync_rules()).unwrap_or_else(|_| "[]".into()),
        );
        if *self.folder_sync_rules_json() != rules {
            self.as_mut().set_folder_sync_rules_json(rules);
            self.as_mut().save();
        }
        // And an automation rule's.
        let rules = QString::from(
            &serde_json::to_string(&crate::settings::automation_rules()).unwrap_or_else(|_| "[]".into()),
        );
        if *self.automation_rules_json() != rules {
            self.as_mut().set_automation_rules_json(rules);
            self.as_mut().save();
        }
        // Only read: writing this snapshot back could undo a save that came
        // in between.
    }

    pub fn restart_walkthrough(mut self: Pin<&mut Self>) {
        self.as_mut().set_walkthrough_step(0);
        self.as_mut().set_walkthrough_completed(false);
        self.save();
    }

    pub fn languages(&self) -> QString {
        QString::from(&crate::i18n::languages_json())
    }

    pub fn font_families(&self) -> QString {
        let families = crate::fonts::fold_families(crate::bridge::native::ffi::ui_font_families(
            &String::from(&self.rust().ui_language),
        ));
        QString::from(&serde_json::to_string(&families).unwrap_or_else(|_| "[]".into()))
    }

    pub fn mark_new_settings_seen(mut self: Pin<&mut Self>, section: &QString) {
        let section = String::from(section);
        let seen = crate::new_settings::after_visiting(&self.seen_new_settings, &section);
        if seen == self.seen_new_settings {
            return;
        }
        self.as_mut().set_new_settings(QString::from(&crate::new_settings::json(&seen)));
        self.as_mut().rust_mut().seen_new_settings = seen;
        self.save();
    }

    pub fn answer_settings_layout_offer(mut self: Pin<&mut Self>, try_it: bool) {
        self.as_mut().rust_mut().settings_layout_offer_done = true;
        self.as_mut().set_settings_layout_offer(false);
        if try_it {
            // Saves through its change handler; save again in case it was on already.
            self.as_mut().set_settings_layout(QString::from(crate::settings::SETTINGS_LAYOUT_ONE_PAGE));
        }
        self.save();
    }

    pub fn host_name(&self) -> QString {
        QString::from(&crate::core_host::host_name())
    }

    pub fn save_window_geometry(
        mut self: Pin<&mut Self>,
        screen: &QString,
        has_position: bool,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        maximized: bool,
    ) {
        let clamped_w = (width.max(crate::settings::MIN_WINDOW_WIDTH as i32) as u32)
            .min(crate::settings::MAX_WINDOW_WIDTH);
        let clamped_h = (height.max(crate::settings::MIN_WINDOW_HEIGHT as i32) as u32)
            .min(crate::settings::MAX_WINDOW_HEIGHT);
        let screen_str = String::from(screen).trim().to_owned();
        let opt_screen = if screen_str.is_empty() { None } else { Some(screen_str.clone()) };
        let (opt_x, opt_y) = if has_position { (Some(x), Some(y)) } else { (None, None) };
        crate::settings::set_window_geometry(opt_screen, opt_x, opt_y, clamped_w, clamped_h, maximized);
        let qscreen = QString::from(&screen_str);
        if *self.window_screen() != qscreen {
            self.as_mut().set_window_screen(qscreen);
        }
        if *self.has_window_position() != has_position {
            self.as_mut().set_has_window_position(has_position);
        }
        if has_position {
            if *self.window_x() != x {
                self.as_mut().set_window_x(x);
            }
            if *self.window_y() != y {
                self.as_mut().set_window_y(y);
            }
        }
        if *self.window_width() != clamped_w as i32 {
            self.as_mut().set_window_width(clamped_w as i32);
        }
        if *self.window_height() != clamped_h as i32 {
            self.as_mut().set_window_height(clamped_h as i32);
        }
        if *self.window_maximized() != maximized {
            self.as_mut().set_window_maximized(maximized);
        }
        self.save();
    }

    pub fn save_shelf_controls(mut self: Pin<&mut Self>, controls: &QString) {
        let Ok(mut controls) =
            serde_json::from_str::<crate::settings::ShelfControls>(&String::from(controls))
        else {
            return;
        };
        controls.normalize();
        self.as_mut()
            .set_shelf_controls(QString::from(&serde_json::to_string(&controls).unwrap_or_default()));
        self.save();
    }

    pub fn save_beside_option(mut self: Pin<&mut Self>, device_id: &QString, options_json: &QString) {
        let id = String::from(device_id);
        let id = id.trim();
        if id.is_empty() {
            return;
        }
        let Ok(opts) =
            serde_json::from_str::<crate::settings::BesideDeviceOptions>(&String::from(options_json))
        else {
            return;
        };
        crate::settings::set_beside_options_for(id, opts);
        let all = crate::settings::beside_options_all();
        self.as_mut()
            .set_beside_options(QString::from(&serde_json::to_string(&all).unwrap_or_else(|_| "{}".into())));
        self.save();
    }

    pub fn preview_beside_zone(self: Pin<&mut Self>, device_id: &QString) {
        self.beside_zone_preview_requested(device_id);
    }

    pub fn save_shelf_geometry(mut self: Pin<&mut Self>, x: i32, y: i32, width: i32, height: i32) {
        let geometry = QString::from(&serde_json::to_string(&[x, y, width, height]).unwrap_or_default());
        if *self.shelf_geometry() != geometry {
            self.as_mut().set_shelf_geometry(geometry);
            self.save();
        }
    }

    pub fn chat_notes_older_than(&self, days: i32) -> i32 {
        let Some(node) = core_host::node() else { return -1 };
        match node.chat_notes_older_than(days.max(0) as u32) {
            Ok(n) => i32::try_from(n).unwrap_or(i32::MAX),
            Err(e) => {
                tracing::warn!(error = %e, "can't count old chat notes");
                -1
            }
        }
    }

    pub fn obs_port(&self) -> i32 {
        i32::from(crate::settings::obs_settings().0)
    }

    pub fn obs_has_password(&self) -> bool {
        crate::settings::obs_settings().1.is_some()
    }

    pub fn usb_debugging_at_start(&self) -> bool {
        crate::settings::usb_debugging()
    }

    pub fn discord_presence_available(&self) -> bool {
        crate::discord_presence::available()
    }

    pub fn save_obs(self: Pin<&mut Self>, port: i32, password: &QString, replace_password: bool) {
        let (current_port, current_password) = crate::settings::obs_settings();
        let port = u16::try_from(port).ok().filter(|&p| p >= 1024).unwrap_or(current_port);
        let protected = if replace_password {
            let password = String::from(password);
            if password.is_empty() {
                None
            } else if let Some(sealed) = crate::settings::protect_obs_password(&password) {
                Some(sealed)
            } else {
                // The one from before stays: better than none, without a word.
                crate::bridge::app::show_message(tr!("Prefs", "Couldn't save the password."));
                current_password
            }
        } else {
            current_password
        };
        crate::settings::set_obs_settings(port, protected);
        self.save();
    }

    pub fn test_obs(&self) {
        let spawned = std::thread::Builder::new().name("obs-test".into()).spawn(|| {
            let message = match crate::deck::send_obs_command("GetVersion") {
                Ok(()) => tr!("Prefs", "Connected to OBS."),
                Err(e) => e,
            };
            crate::bridge::app::show_message(message);
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "can't test the OBS connection");
        }
    }

    pub fn pinned_apps(&self, device_id: &QString) -> QString {
        let pins = crate::settings::pinned_apps(&String::from(device_id));
        QString::from(&serde_json::to_string(&pins).unwrap_or_else(|_| "[]".into()))
    }

    pub fn set_app_pinned(mut self: Pin<&mut Self>, device_id: &QString, pkg: &QString, on: bool) {
        crate::settings::set_app_pinned(&String::from(device_id), &String::from(pkg), on);
        let next = self.pins_revision().wrapping_add(1);
        self.as_mut().set_pins_revision(next);
        self.save();
    }

    pub fn move_pinned_app(mut self: Pin<&mut Self>, device_id: &QString, key: &QString, to: &QString) {
        if !crate::settings::move_pinned_app(&String::from(device_id), &String::from(key), &String::from(to))
        {
            return;
        }
        let next = self.pins_revision().wrapping_add(1);
        self.as_mut().set_pins_revision(next);
        self.save();
    }

    pub fn pins_apps_everywhere(&self) -> bool {
        crate::settings::shared_pinned_apps().is_some()
    }

    pub fn set_pins_apps_everywhere(mut self: Pin<&mut Self>, on: bool) {
        crate::settings::set_pin_apps_everywhere(&paired_in_order(), on);
        let next = self.pins_revision().wrapping_add(1);
        self.as_mut().set_pins_revision(next);
        self.save();
    }

    pub fn hidden_apps(&self, device_id: &QString) -> QString {
        let hidden = crate::settings::hidden_apps(&String::from(device_id));
        QString::from(&serde_json::to_string(&hidden).unwrap_or_else(|_| "[]".into()))
    }

    pub fn set_app_hidden(mut self: Pin<&mut Self>, device_id: &QString, key: &QString, on: bool) {
        crate::settings::set_app_hidden(&String::from(device_id), &String::from(key), on);
        let next = self.pins_revision().wrapping_add(1);
        self.as_mut().set_pins_revision(next);
        self.save();
    }

    pub fn hides_apps_everywhere(&self) -> bool {
        crate::settings::shared_hidden_apps().is_some()
    }

    pub fn set_hides_apps_everywhere(mut self: Pin<&mut Self>, on: bool) {
        let paired: Vec<String> =
            core_host::host().hub.read(|s| s.devices.iter().map(|d| d.id.to_string()).collect());
        crate::settings::set_hide_apps_everywhere(&paired, on);
        let next = self.pins_revision().wrapping_add(1);
        self.as_mut().set_pins_revision(next);
        self.save();
    }

    pub fn app_groups(&self) -> QString {
        let groups = crate::settings::app_groups_all();
        QString::from(&serde_json::to_string(&groups).unwrap_or_else(|_| "[]".into()))
    }

    pub fn save_app_group(
        mut self: Pin<&mut Self>,
        id: &QString,
        device_id: &QString,
        name: &QString,
        apps: &QString,
    ) -> QString {
        let mut id = String::from(id);
        if id.is_empty() {
            id = nectarlink_core::beacon::uuid_string(&rand::random());
        }
        let group = crate::settings::AppGroup {
            id: id.clone(),
            device: String::from(device_id),
            name: String::from(name),
            apps: serde_json::from_str(&String::from(apps)).unwrap_or_default(),
        };
        if !crate::settings::save_app_group(group) {
            return QString::default();
        }
        self.as_mut().app_groups_changed();
        QString::from(&id)
    }

    pub fn remove_app_group(self: Pin<&mut Self>, id: &QString) {
        crate::settings::remove_app_group(&String::from(id));
        self.app_groups_changed();
    }

    /// Saves the groups; the Apps page and the Deck, which names them, show them.
    fn app_groups_changed(mut self: Pin<&mut Self>) {
        let next = self.pins_revision().wrapping_add(1);
        self.as_mut().set_pins_revision(next);
        self.save();
        core_host::host().hub.changed(crate::state::Changes::DECK);
    }

    pub fn hide_off_apps(&self, device_id: &QString) -> bool {
        crate::settings::apps_hide_off(&String::from(device_id))
    }

    pub fn set_hide_off_apps(mut self: Pin<&mut Self>, device_id: &QString, on: bool) {
        crate::settings::set_apps_hide_off(&String::from(device_id), on);
        let next = self.pins_revision().wrapping_add(1);
        self.as_mut().set_pins_revision(next);
        self.save();
    }

    pub fn set_rail_pinned(self: Pin<&mut Self>, device_id: &QString, on: bool) {
        let id = String::from(device_id);
        let list = crate::settings::with_rail_pinned(paired_rail_devices(), &id, on);
        self.apply_rail_devices(list);
    }

    pub fn move_rail_device(self: Pin<&mut Self>, device_id: &QString, to: i32) {
        let id = String::from(device_id);
        let to = usize::try_from(to).unwrap_or(0);
        let list = crate::settings::with_rail_moved(paired_rail_devices(), &id, to);
        self.apply_rail_devices(list);
    }

    pub fn max_rail_devices(&self) -> i32 {
        crate::settings::MAX_RAIL_DEVICES as i32
    }

    fn apply_rail_devices(mut self: Pin<&mut Self>, list: Vec<String>) {
        crate::settings::set_rail_devices(list);
        let json = rail_devices_json(&crate::settings::rail_devices());
        if *self.rail_devices() != json {
            self.as_mut().set_rail_devices(json);
            self.save();
        }
    }

    pub fn move_rail_page(self: Pin<&mut Self>, page: &QString, to: i32) {
        let key = String::from(page);
        let to = usize::try_from(to).unwrap_or(0);
        let list = crate::settings::with_rail_page_moved(crate::settings::rail_pages(), &key, to);
        self.apply_rail_pages(list);
    }

    pub fn reset_rail_pages(self: Pin<&mut Self>) {
        self.apply_rail_pages(Vec::new());
    }

    pub fn set_rail_page_hidden(mut self: Pin<&mut Self>, page: &QString, hidden: bool) {
        let list = crate::settings::with_rail_page_hidden(
            &crate::settings::hidden_rail_pages(),
            &String::from(page),
            hidden,
        );
        crate::settings::set_hidden_rail_pages(&list);
        let json = hidden_rail_pages_json(&crate::settings::hidden_rail_pages());
        if *self.hidden_rail_pages() != json {
            self.as_mut().set_hidden_rail_pages(json);
            self.save();
        }
    }

    fn apply_rail_pages(mut self: Pin<&mut Self>, list: Vec<String>) {
        crate::settings::set_rail_pages(list);
        let stored = crate::settings::rail_pages();
        let json = rail_pages_json(&stored);
        let custom = !crate::settings::is_default_rail_pages(&stored);
        let mut changed = false;
        if *self.rail_pages() != json {
            self.as_mut().set_rail_pages(json);
            changed = true;
        }
        if *self.rail_pages_custom() != custom {
            self.as_mut().set_rail_pages_custom(custom);
            changed = true;
        }
        if changed {
            self.save();
        }
    }

    pub fn set_nickname(self: Pin<&mut Self>, device_id: &QString, nickname: &QString) {
        let dev = String::from(device_id);
        let nick = String::from(nickname);
        crate::settings::set_nickname(&dev, if nick.trim().is_empty() { None } else { Some(nick) });
        self.save();
        core_host::host().hub.changed(crate::state::Changes::DEVICES);
    }

    pub fn home_catalog(&self) -> QString {
        QString::from(&home_layout::catalog_json(home_layout::phone_catalog()))
    }

    pub fn home_layout(&self, device_id: &QString) -> QString {
        let device = String::from(device_id);
        let layout = crate::settings::with_home_layouts(|all| all.get(&device, home_layout::phone_catalog()));
        QString::from(&home_layout::to_json(&layout))
    }

    pub fn preview_home_layout(&self, layout: &QString, op: &QString) -> QString {
        let catalog = home_layout::phone_catalog();
        let (Some(layout), Some(op)) = (
            home_layout::from_json(&String::from(layout), catalog),
            home_layout::op_from_json(&String::from(op)),
        ) else {
            return QString::default();
        };
        layout.apply(&op, catalog).map(|next| QString::from(&home_layout::to_json(&next))).unwrap_or_default()
    }

    pub fn change_home_layout(self: Pin<&mut Self>, device_id: &QString, op: &QString) -> bool {
        let Some(op) = home_layout::op_from_json(&String::from(op)) else {
            tracing::warn!("a Home layout change that can't be read");
            return false;
        };
        let catalog = home_layout::phone_catalog();
        self.commit_home_layout(&String::from(device_id), |current| current.apply(&op, catalog))
    }

    pub fn set_home_layout(self: Pin<&mut Self>, device_id: &QString, layout: &QString) -> bool {
        let Some(next) = home_layout::from_json(&String::from(layout), home_layout::phone_catalog()) else {
            tracing::warn!("a Home layout that can't be read");
            return false;
        };
        self.commit_home_layout(&String::from(device_id), |current| (next != *current).then_some(next))
    }

    pub fn undo_home_layout(self: Pin<&mut Self>, device_id: &QString) -> bool {
        self.step_home_history(&String::from(device_id), home_layout::History::undo)
    }

    pub fn redo_home_layout(self: Pin<&mut Self>, device_id: &QString) -> bool {
        self.step_home_history(&String::from(device_id), home_layout::History::redo)
    }

    pub fn reset_home_layout(self: Pin<&mut Self>, device_id: &QString) -> bool {
        let catalog = home_layout::phone_catalog();
        self.commit_home_layout(&String::from(device_id), |current| {
            let next = current.reset(catalog);
            (next != *current).then_some(next)
        })
    }

    pub fn begin_home_edit(mut self: Pin<&mut Self>, device_id: &QString) {
        let device = String::from(device_id);
        let current =
            crate::settings::with_home_layouts(|all| all.get(&device, home_layout::phone_catalog()));
        {
            let mut rust = self.as_mut().rust_mut();
            rust.home_history_device = device;
            rust.home_history.begin_session(current);
        }
        self.as_mut().set_home_can_undo(false);
        self.as_mut().set_home_can_redo(false);
    }

    pub fn end_home_edit(mut self: Pin<&mut Self>, device_id: &QString) -> bool {
        let device = String::from(device_id);
        let current =
            crate::settings::with_home_layouts(|all| all.get(&device, home_layout::phone_catalog()));
        let changed = {
            let mut rust = self.as_mut().rust_mut();
            rust.home_history_device == device && rust.home_history.end_session(&current)
        };
        // Edit mode has shown the New pills.
        if crate::settings::with_home_layouts(|all| all.clear_fresh(&device)) || changed {
            self.home_layout_changed();
        }
        changed
    }

    pub fn revert_home_edit(mut self: Pin<&mut Self>, device_id: &QString) -> bool {
        let device = String::from(device_id);
        let current =
            crate::settings::with_home_layouts(|all| all.get(&device, home_layout::phone_catalog()));
        let start = {
            let mut rust = self.as_mut().rust_mut();
            if rust.home_history_device != device {
                return false;
            }
            rust.home_history.revert_session(current)
        };
        let Some(start) = start else { return false };
        crate::settings::with_home_layouts(|all| all.set(&device, start));
        self.home_layout_changed();
        true
    }

    pub fn use_home_layout_for_all(self: Pin<&mut Self>, device_id: &QString, others: &QString) {
        let device = String::from(device_id);
        let others: Vec<String> = serde_json::from_str(&String::from(others)).unwrap_or_default();
        crate::settings::with_home_layouts(|all| {
            all.use_for_all(&device, &others, home_layout::phone_catalog())
        });
        self.home_layout_changed();
    }

    pub fn reset_all_home_layouts(mut self: Pin<&mut Self>) -> bool {
        let previous = crate::settings::with_home_layouts(|all| {
            let previous = all.clone();
            all.layouts.clear();
            previous
        });
        if previous.layouts.is_empty() {
            return false;
        }
        {
            let mut rust = self.as_mut().rust_mut();
            rust.home_reset_backup = Some(previous);
            rust.home_history = home_layout::History::default();
        }
        self.home_layout_changed();
        true
    }

    pub fn undo_reset_all_home_layouts(mut self: Pin<&mut Self>) -> bool {
        let Some(backup) = self.as_mut().rust_mut().home_reset_backup.take() else { return false };
        crate::settings::with_home_layouts(|all| all.layouts = backup.layouts);
        self.home_layout_changed();
        true
    }

    /// Makes `change` to a phone's Home as one undo step, saves it and tells the page.
    fn commit_home_layout(
        mut self: Pin<&mut Self>,
        device: &str,
        change: impl FnOnce(&home_layout::HomeLayout) -> Option<home_layout::HomeLayout>,
    ) -> bool {
        if device.is_empty() {
            return false;
        }
        let current = crate::settings::with_home_layouts(|all| all.get(device, home_layout::phone_catalog()));
        let Some(next) = change(&current) else { return false };
        {
            let mut rust = self.as_mut().rust_mut();
            if rust.home_history_device != device {
                rust.home_history = home_layout::History::default();
                rust.home_history_device = device.to_owned();
            }
            rust.home_history.record(current);
        }
        crate::settings::with_home_layouts(|all| all.set(device, next));
        self.home_layout_changed();
        true
    }

    /// One step back or forward through the Home being arranged.
    fn step_home_history(
        mut self: Pin<&mut Self>,
        device: &str,
        step: fn(&mut home_layout::History, home_layout::HomeLayout) -> Option<home_layout::HomeLayout>,
    ) -> bool {
        let current = crate::settings::with_home_layouts(|all| all.get(device, home_layout::phone_catalog()));
        let next = {
            let mut rust = self.as_mut().rust_mut();
            if rust.home_history_device != device {
                return false;
            }
            step(&mut rust.home_history, current)
        };
        let Some(next) = next else { return false };
        crate::settings::with_home_layouts(|all| all.set(device, next));
        self.home_layout_changed();
        true
    }

    /// The Home page reads the layout again, and it's saved.
    fn home_layout_changed(mut self: Pin<&mut Self>) {
        let (can_undo, can_redo) = (self.rust().home_history.can_undo(), self.rust().home_history.can_redo());
        self.as_mut().set_home_can_undo(can_undo);
        self.as_mut().set_home_can_redo(can_redo);
        let next = self.home_layout_revision().wrapping_add(1);
        self.as_mut().set_home_layout_revision(next);
        self.save();
    }

    pub fn choose_recordings_folder(mut self: Pin<&mut Self>, url: &QString) {
        let pick = self.recordings_pick.wrapping_add(1);
        self.as_mut().rust_mut().recordings_pick = pick;
        let Some(path) = local_folder(url, "recordings") else {
            return;
        };
        let qt = self.qt_thread();
        // Tries a file in it, which on a network drive can take seconds.
        nectarlink_core::threads::spawn("recordings-folder", move || {
            let writable = crate::settings::folder_is_writable(&path);
            let _ = qt.queue(move |mut p| {
                if p.recordings_pick != pick {
                    return;
                }
                if !writable {
                    folder_unwritable("recordings");
                    return;
                }
                p.as_mut().rust_mut().custom_recordings_folder = Some(path.clone());
                p.as_mut().set_recordings_folder(QString::from(&path.to_string_lossy().into_owned()));
                p.as_mut().set_recordings_folder_is_default(false);
                crate::recordings::set_folder(Some(path));
                p.save();
            });
        });
    }

    pub fn choose_received_folder(mut self: Pin<&mut Self>, url: &QString) {
        let pick = self.received_pick.wrapping_add(1);
        self.as_mut().rust_mut().received_pick = pick;
        let Some(path) = local_folder(url, "received files") else {
            return;
        };
        let qt = self.qt_thread();
        nectarlink_core::threads::spawn("received-folder", move || {
            let (dir, unavailable) =
                crate::settings::pick_received_folder(Some(&path), core_host::default_downloads_dir());
            let _ = qt.queue(move |mut p| {
                if p.received_pick != pick {
                    return;
                }
                if unavailable {
                    folder_unwritable("received files");
                    return;
                }
                crate::settings::set_received_folder(Some(dir));
                core_host::use_received_folder();
                p.as_mut().show_received_folder();
                p.save();
            });
        });
    }

    pub fn reset_received_folder(mut self: Pin<&mut Self>) {
        let pick = self.received_pick.wrapping_add(1);
        self.as_mut().rust_mut().received_pick = pick;
        crate::settings::set_received_folder(None);
        core_host::use_received_folder();
        self.as_mut().show_received_folder();
        self.save();
    }

    /// Shows where received files go now.
    fn show_received_folder(mut self: Pin<&mut Self>) {
        let dir = core_host::downloads_dir();
        self.as_mut().set_received_folder(QString::from(&dir.to_string_lossy().into_owned()));
        self.as_mut().set_received_folder_is_default(crate::settings::received_folder().is_none());
        self.as_mut().set_received_folder_unavailable(core_host::downloads_dir_passed_over());
    }

    pub fn choose_phones_folder(mut self: Pin<&mut Self>, url: &QString) {
        let pick = self.phones_pick.wrapping_add(1);
        self.as_mut().rust_mut().phones_pick = pick;
        let Some(path) = local_folder(url, "phones' folders") else {
            return;
        };
        let qt = self.qt_thread();
        // The folder's drive may take a moment to answer.
        nectarlink_core::threads::spawn("phones-folder", move || {
            // As the system lists what's mounted there.
            let dir = std::fs::canonicalize(&path).ok().filter(|dir| takes_phones(dir));
            let _ = qt.queue(move |p| {
                if p.phones_pick != pick {
                    return;
                }
                match dir {
                    Some(dir) => p.use_phones_folder(Some(dir)),
                    None => folder_unwritable("phones' folders"),
                }
            });
        });
    }

    pub fn reset_phones_folder(mut self: Pin<&mut Self>) {
        let pick = self.phones_pick.wrapping_add(1);
        self.as_mut().rust_mut().phones_pick = pick;
        self.use_phones_folder(None);
    }

    fn use_phones_folder(mut self: Pin<&mut Self>, folder: Option<PathBuf>) {
        crate::settings::set_phones_folder(folder);
        #[cfg(target_os = "linux")]
        crate::platform::storage::phones_folder_chosen();
        self.as_mut().show_phones_folder();
        self.save();
    }

    /// Shows where the phones' folders are now.
    fn show_phones_folder(mut self: Pin<&mut Self>) {
        #[cfg(target_os = "linux")]
        let (dir, unavailable, needs) = (
            crate::platform::storage::phones_folder().unwrap_or_default(),
            crate::platform::storage::phones_folder_passed_over(),
            crate::platform::storage::needs_fuse().unwrap_or_default(),
        );
        #[cfg(not(target_os = "linux"))]
        let (dir, unavailable, needs) = (PathBuf::new(), false, String::new());
        self.as_mut().set_phones_folder(QString::from(&dir.to_string_lossy().into_owned()));
        self.as_mut().set_phones_folder_is_default(crate::settings::phones_folder().is_none());
        self.as_mut().set_phones_folder_unavailable(unavailable);
        self.as_mut().set_phones_folder_needs(QString::from(&needs));
    }

    pub fn reset_recordings_folder(mut self: Pin<&mut Self>) {
        let default = crate::recordings::default_folder();
        let pick = self.recordings_pick.wrapping_add(1);
        self.as_mut().rust_mut().recordings_pick = pick;
        self.as_mut().rust_mut().custom_recordings_folder = None;
        self.as_mut().set_recordings_folder(QString::from(&default.to_string_lossy().into_owned()));
        self.as_mut().set_recordings_folder_is_default(true);
        crate::recordings::set_folder(None);
        self.save();
    }

    /// Shows `path` as the ring sound and keeps it for saving.
    fn show_ring_sound(mut self: Pin<&mut Self>, path: Option<PathBuf>) {
        let name = path.as_deref().map(crate::ring_sound::display_name).unwrap_or_default();
        let missing = path.is_some() && crate::ring_sound::playable(path.as_deref()).is_none();
        self.as_mut().set_ring_sound_name(QString::from(&name));
        self.as_mut().set_ring_sound_missing(missing);
        self.as_mut().rust_mut().ring_sound = path;
    }

    pub fn choose_ring_sound(mut self: Pin<&mut Self>, url: &QString) {
        let Some(path) = folder_from_url(url) else {
            return;
        };
        crate::settings::set_ring_sound(Some(path.clone()));
        self.as_mut().show_ring_sound(Some(path));
        self.save();
    }

    pub fn reset_ring_sound(mut self: Pin<&mut Self>) {
        crate::settings::set_ring_sound(None);
        self.as_mut().show_ring_sound(None);
        self.save();
    }

    pub fn preview_ring_sound(mut self: Pin<&mut Self>) {
        // The file may have come back, or gone, since Settings opened.
        let path = self.rust().ring_sound.clone();
        self.as_mut().show_ring_sound(path);
        crate::ring_sound::preview();
    }

    pub fn stop_ring_sound_preview(self: Pin<&mut Self>) {
        crate::ring_sound::stop_preview();
    }

    pub fn ring_sound_patterns(&self) -> QString {
        let patterns: Vec<String> =
            crate::ring_sound::EXTENSIONS.iter().map(|ext| format!("*.{ext}")).collect();
        QString::from(&patterns.join(" "))
    }

    pub fn add_folder_sync_rule(
        mut self: Pin<&mut Self>,
        device_id: &QString,
        phone_folder: &QString,
        pc_folder: &QString,
        mode: &QString,
        remove_deleted: bool,
        ignore_patterns: &QString,
        include_dotfiles: bool,
    ) {
        let raw_pc = QUrl::from(pc_folder)
            .to_local_file()
            .map(|p| String::from(&p))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| String::from(pc_folder));
        let pc_trimmed = raw_pc.trim();
        let Some(phone_trimmed) = crate::folder_sync::phone_folder_path(&String::from(phone_folder)) else {
            return;
        };
        let phone_id = String::from(device_id).trim().to_owned();
        if pc_trimmed.is_empty() || phone_trimmed.is_empty() || phone_id.is_empty() {
            return;
        }
        let mut rules = crate::settings::folder_sync_rules();
        let mut rule = crate::folder_sync::FolderSyncRule::between(
            &phone_id,
            phone_trimmed,
            pc_trimmed.to_owned(),
            &String::from(mode),
        );
        if sync_clash(&rule, &rules) {
            return;
        }
        rule.id = new_rule_id("sync", rules.iter().map(|r| r.id.as_str()));
        rule.remove_deleted = remove_deleted && rule.mode != crate::folder_sync::MODE_PC_TO_PHONE;
        rule.ignore_patterns = crate::folder_sync::parse_ignore_patterns(&String::from(ignore_patterns));
        rule.include_dotfiles = include_dotfiles;
        rules.push(rule);
        let json = serde_json::to_string(&rules).unwrap_or_else(|_| "[]".into());
        crate::settings::set_folder_sync_rules(rules);
        self.as_mut().set_folder_sync_rules_json(QString::from(&json));
        self.save();
    }

    pub fn validate_ignore_patterns(&self, patterns: &QString) -> QString {
        match crate::folder_sync::validate_ignore_patterns(&String::from(patterns)) {
            Some((line, _)) => QString::from(&tr!("FolderSync", "Invalid ignore pattern on line %1.", line)),
            None => QString::default(),
        }
    }

    pub fn local_folder(&self, url: &QString) -> QString {
        QString::from(&folder_from_url(url).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default())
    }

    pub fn folder_url(&self, path: &QString) -> QString {
        if String::from(path).trim().is_empty() {
            return QString::default();
        }
        QUrl::from_local_file(path).to_qstring()
    }

    pub fn update_folder_sync_rule(
        mut self: Pin<&mut Self>,
        rule_id: &QString,
        phone_folder: &QString,
        pc_folder: &QString,
        mode: &QString,
        remove_deleted: bool,
        ignore_patterns: &QString,
        include_dotfiles: bool,
    ) {
        let id = String::from(rule_id);
        let raw_pc = QUrl::from(pc_folder)
            .to_local_file()
            .map(|p| String::from(&p))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| String::from(pc_folder));
        let pc_trimmed = raw_pc.trim().to_owned();
        let Some(phone_trimmed) = crate::folder_sync::phone_folder_path(&String::from(phone_folder)) else {
            return;
        };
        if pc_trimmed.is_empty() {
            return;
        }
        let patterns = crate::folder_sync::parse_ignore_patterns(&String::from(ignore_patterns));
        let mut rules = crate::settings::folder_sync_rules();
        let Some(phone) = rules.iter().find(|r| r.id == id).map(|r| r.phone_id.clone()) else { return };
        let wanted = crate::folder_sync::FolderSyncRule::between(
            &phone,
            phone_trimmed.clone(),
            pc_trimmed.clone(),
            &String::from(mode),
        );
        let others: Vec<_> = rules.iter().filter(|r| r.id != id).cloned().collect();
        if sync_clash(&wanted, &others) {
            return;
        }
        let mode = wanted.mode;
        let Some(rule) = rules.iter_mut().find(|r| r.id == id) else { return };
        // Other folders: what was synced before says nothing about them.
        let moved = rule.phone_folder != phone_trimmed || rule.pc_folder != pc_trimmed;
        rule.phone_folder = phone_trimmed;
        rule.pc_folder = pc_trimmed;
        rule.remove_deleted = remove_deleted && mode != crate::folder_sync::MODE_PC_TO_PHONE;
        rule.mode = mode;
        rule.ignore_patterns = patterns;
        rule.include_dotfiles = include_dotfiles;
        let json = serde_json::to_string(&rules).unwrap_or_else(|_| "[]".into());
        if moved {
            crate::folder_sync::replace_rules(rules, &id);
        } else {
            crate::settings::set_folder_sync_rules(rules);
        }
        self.as_mut().set_folder_sync_rules_json(QString::from(&json));
        self.save();
    }

    pub fn remove_folder_sync_rule(mut self: Pin<&mut Self>, rule_id: &QString) {
        let id = String::from(rule_id);
        let mut rules = crate::settings::folder_sync_rules();
        rules.retain(|r| r.id != id);
        let json = serde_json::to_string(&rules).unwrap_or_else(|_| "[]".into());
        crate::folder_sync::replace_rules(rules, &id);
        self.as_mut().set_folder_sync_rules_json(QString::from(&json));
        self.save();
    }

    pub fn set_folder_sync_rule_enabled(mut self: Pin<&mut Self>, rule_id: &QString, enabled: bool) {
        let id = String::from(rule_id);
        let mut rules = crate::settings::folder_sync_rules();
        let others: Vec<_> = rules.iter().filter(|r| r.id != id).cloned().collect();
        if let Some(rule) = rules.iter_mut().find(|r| r.id == id) {
            // The switch goes back by itself when nothing changed.
            if enabled && sync_clash(rule, &others) {
                return;
            }
            rule.enabled = enabled;
        }
        let json = serde_json::to_string(&rules).unwrap_or_else(|_| "[]".into());
        crate::settings::set_folder_sync_rules(rules);
        self.as_mut().set_folder_sync_rules_json(QString::from(&json));
        self.save();
    }

    pub fn sync_folders_now(self: Pin<&mut Self>) {
        let _ = self;
        crate::folder_sync::trigger_sync_now();
    }

    pub fn folder_sync_shown(&self) {
        crate::folder_sync::hurry_poller();
    }

    pub fn add_automation_rule(
        mut self: Pin<&mut Self>,
        trigger: &QString,
        action: &QString,
        param: &QString,
    ) {
        let trig = String::from(trigger).trim().to_owned();
        let act = String::from(action).trim().to_owned();
        if trig.is_empty() || act.is_empty() {
            return;
        }
        let arg = String::from(param).trim().to_owned();
        let mut rules = crate::settings::automation_rules();
        // The same rule twice would act twice: the one there is turned on.
        if let Some(same) = rules
            .iter_mut()
            .find(|r| r.trigger == trig && r.action_kind == act && r.action_arg == arg && r.device.is_none())
        {
            same.enabled = true;
        } else {
            let next_id = new_rule_id("auto", rules.iter().map(|r| r.id.as_str()));
            rules.push(crate::automations::AutomationRule {
                id: next_id,
                name: format!("{trig} → {act}"),
                enabled: true,
                trigger: trig,
                action_kind: act,
                action_arg: arg,
                device: None,
            });
        }
        let json = serde_json::to_string(&rules).unwrap_or_else(|_| "[]".into());
        crate::settings::set_automation_rules(rules);
        self.as_mut().set_automation_rules_json(QString::from(&json));
        self.save();
    }

    pub fn save_automation_rule(mut self: Pin<&mut Self>, rule: &QString) {
        let mut rules = crate::settings::automation_rules();
        let id = new_rule_id("auto", rules.iter().map(|r| r.id.as_str()));
        let Some(rule) = crate::automations::rule_from_editor(&String::from(rule), id) else {
            return;
        };
        rules.push(rule);
        let json = serde_json::to_string(&rules).unwrap_or_else(|_| "[]".into());
        crate::settings::set_automation_rules(rules);
        self.as_mut().set_automation_rules_json(QString::from(&json));
        self.save();
    }

    pub fn remove_automation_rule(mut self: Pin<&mut Self>, rule_id: &QString) {
        let id = String::from(rule_id);
        let mut rules = crate::settings::automation_rules();
        rules.retain(|r| r.id != id);
        let json = serde_json::to_string(&rules).unwrap_or_else(|_| "[]".into());
        crate::settings::set_automation_rules(rules);
        self.as_mut().set_automation_rules_json(QString::from(&json));
        self.save();
    }

    pub fn refresh_desktop_shortcuts(self: Pin<&mut Self>) {
        #[cfg(target_os = "linux")]
        {
            let now = QString::from(&crate::platform::tray::desktop_shortcuts_json());
            if *self.desktop_shortcuts_json() != now {
                self.set_desktop_shortcuts_json(now);
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = self;
    }

    pub fn change_desktop_shortcuts(&self) {
        #[cfg(target_os = "linux")]
        crate::platform::tray::change_desktop_shortcuts();
    }

    pub fn can_tell_if_used(&self) -> bool {
        crate::automations::can_tell_if_used()
    }

    pub fn set_automation_rule_device(mut self: Pin<&mut Self>, rule_id: &QString, device: &QString) {
        let id = String::from(rule_id);
        let device = String::from(device);
        let mut rules = crate::settings::automation_rules();
        if let Some(rule) = rules.iter_mut().find(|r| r.id == id) {
            rule.device = (!device.is_empty()).then_some(device);
        }
        let json = serde_json::to_string(&rules).unwrap_or_else(|_| "[]".into());
        crate::settings::set_automation_rules(rules);
        self.as_mut().set_automation_rules_json(QString::from(&json));
        self.save();
    }

    pub fn set_automation_rule_enabled(mut self: Pin<&mut Self>, rule_id: &QString, enabled: bool) {
        let id = String::from(rule_id);
        let mut rules = crate::settings::automation_rules();
        if let Some(rule) = rules.iter_mut().find(|r| r.id == id) {
            rule.enabled = enabled;
        }
        let json = serde_json::to_string(&rules).unwrap_or_else(|_| "[]".into());
        crate::settings::set_automation_rules(rules);
        self.as_mut().set_automation_rules_json(QString::from(&json));
        self.save();
    }

    pub fn running_clipboard_apps(self: Pin<&mut Self>) {
        #[cfg(windows)]
        {
            let qt = self.qt_thread();
            if nectarlink_core::threads::spawn("clipboard-apps", move || {
                let running = crate::platform::clipboard::running_windowed_apps();
                let apps = serde_json::to_string(&running).unwrap_or_else(|_| "[]".into());
                let lists = crate::settings::clipboard_exclusion_lists();
                let saved = clipboard_entries_json(&lists.0, &lists.1, true);
                let _ = qt.queue(move |mut p| {
                    // Keep edits made while the shell was looking up icons.
                    if crate::settings::clipboard_exclusion_lists() == lists {
                        p.as_mut().set_clipboard_excluded_apps(QString::from(&saved));
                    }
                    p.running_clipboard_apps_ready(QString::from(&apps));
                });
            })
            .is_some()
            {
                return;
            }
        }
        self.running_clipboard_apps_ready(QString::from("[]"));
    }

    pub fn add_clipboard_excluded_app(mut self: Pin<&mut Self>, app: &QString) {
        let candidate = if let Some(path) = folder_from_url(app) {
            #[cfg(windows)]
            crate::platform::clipboard::remember_app_path(&path);
            path.to_string_lossy().into_owned()
        } else {
            String::from(app)
        };
        let (cur_excluded, cur_history_only) = crate::settings::clipboard_exclusion_lists();
        let (next_excluded, next_history_only) = crate::settings::add_clipboard_excluded_app(
            cur_excluded.clone(),
            cur_history_only.clone(),
            &candidate,
            crate::settings::ClipboardAppExclusion::Excluded,
        );
        if next_excluded == cur_excluded && next_history_only == cur_history_only {
            return;
        }
        crate::settings::set_clipboard_exclusion_lists(next_excluded.clone(), next_history_only.clone());
        self.as_mut().set_clipboard_excluded_apps(clipboard_excluded_apps_json(
            &next_excluded,
            &next_history_only,
            true,
        ));
        self.save();
    }

    pub fn remove_clipboard_excluded_app(mut self: Pin<&mut Self>, exe: &QString) {
        let (cur_excluded, cur_history_only) = crate::settings::clipboard_exclusion_lists();
        let (next_excluded, next_history_only) = crate::settings::remove_clipboard_excluded_app(
            cur_excluded.clone(),
            cur_history_only.clone(),
            &String::from(exe),
        );
        if next_excluded == cur_excluded && next_history_only == cur_history_only {
            return;
        }
        crate::settings::set_clipboard_exclusion_lists(next_excluded.clone(), next_history_only.clone());
        self.as_mut().set_clipboard_excluded_apps(clipboard_excluded_apps_json(
            &next_excluded,
            &next_history_only,
            true,
        ));
        self.save();
    }

    pub fn set_clipboard_excluded_app_mode(mut self: Pin<&mut Self>, exe: &QString, mode: &QString) {
        let parsed = crate::settings::ClipboardAppExclusion::parse(&String::from(mode));
        let (cur_excluded, cur_history_only) = crate::settings::clipboard_exclusion_lists();
        let (next_excluded, next_history_only) = crate::settings::set_clipboard_excluded_app_mode(
            cur_excluded.clone(),
            cur_history_only.clone(),
            &String::from(exe),
            parsed,
        );
        if next_excluded == cur_excluded && next_history_only == cur_history_only {
            return;
        }
        crate::settings::set_clipboard_exclusion_lists(next_excluded.clone(), next_history_only.clone());
        self.as_mut().set_clipboard_excluded_apps(clipboard_excluded_apps_json(
            &next_excluded,
            &next_history_only,
            true,
        ));
        self.save();
    }

    fn current_settings(&self) -> Settings {
        let p = self.rust();
        let (win_screen, win_x, win_y, win_w, win_h, win_max) = crate::settings::window_geometry();
        let (pc_audio_on, pc_audio_phone) = crate::settings::saved_pc_audio();
        let beside_places = crate::settings::beside_places();
        let (phone_beside, phone_beside_side) = crate::settings::place_for_older(&beside_places);
        Settings {
            theme: Theme::parse(&String::from(&p.theme)),
            seed: String::from(&p.seed),
            color_mode: match String::from(&p.color_mode).as_str() {
                "light" => ColorMode::Light,
                "dark" => ColorMode::Dark,
                _ => ColorMode::System,
            },
            amoled: p.amoled,
            backdrop: p.backdrop,
            fluent_backdrop: crate::settings::normalize_fluent_backdrop(&String::from(&p.fluent_backdrop)),
            comb_motion: p.comb_motion,
            smooth_motion: p.smooth_motion,
            system_title_bar: p.system_title_bar,
            first_phone_off: String::from(&p.first_phone_off),
            close_to_tray: p.close_to_tray,
            close_choice_made: p.close_choice_made,
            hide_tray_icon: p.hide_tray_icon,
            tray_one_colour: p.tray_one_colour,
            // Whatever is saved now is the choice, not the old default.
            tray_icon_default_applied: true,
            tray_left_click: crate::settings::normalize_tray_left_click(&String::from(&p.tray_left_click)),
            tray_double_click: crate::settings::normalize_tray_double_click(&String::from(
                &p.tray_double_click,
            )),
            tray_middle_click: crate::settings::normalize_tray_middle_click(&String::from(
                &p.tray_middle_click,
            )),
            tray_middle_double_click: crate::settings::normalize_tray_middle_double_click(&String::from(
                &p.tray_middle_double_click,
            )),
            tray_wheel: crate::settings::normalize_tray_wheel(&String::from(&p.tray_wheel)),
            tray_hover: crate::settings::normalize_tray_hover(&String::from(&p.tray_hover)),
            media_tray: p.media_tray,
            media_tray_keep: p.media_tray_keep,
            media_tray_hover: crate::settings::normalize_media_tray_hover(&String::from(&p.media_tray_hover)),
            media_tray_wheel: crate::settings::normalize_media_tray_wheel(&String::from(&p.media_tray_wheel)),
            media_tray_left_click: crate::settings::normalize_media_tray_left_click(&String::from(
                &p.media_tray_left_click,
            )),
            media_tray_double_click: crate::settings::normalize_media_tray_double_click(&String::from(
                &p.media_tray_double_click,
            )),
            media_tray_middle_click: crate::settings::normalize_media_tray_middle_click(&String::from(
                &p.media_tray_middle_click,
            )),
            media_tray_middle_double_click: crate::settings::normalize_media_tray_middle_double_click(
                &String::from(&p.media_tray_middle_double_click),
            ),
            skip_seconds: crate::settings::normalize_skip_seconds(
                u16::try_from(p.skip_seconds).unwrap_or_default(),
            ),
            detailed_log: p.detailed_log,
            local_contacts_system: p.local_contacts_system,
            auto_clipboard: p.auto_clipboard,
            clipboard_history: p.clipboard_history,
            clipboard_move_to_top: p.clipboard_move_to_top,
            offline_clipboard_retry: crate::settings::normalize_offline_clipboard_retry(&String::from(
                &p.offline_clipboard_retry,
            ))
            .into(),
            suggest_clipboard_actions: p.suggest_clipboard_actions,
            auto_copy_otp: p.auto_copy_otp,
            open_notifications_in_app: p.open_notifications_in_app,
            app_icon_badge: p.app_icon_badge,
            clear_copied_otp: p.clear_copied_otp,
            mark_read_on_phone: p.mark_read_on_phone,
            show_chat_apps_in_messages: p.show_chat_apps_in_messages,
            // Older versions read the switch: on for Pause.
            pause_media_on_call: crate::settings::CallMedia::parse(&String::from(&p.call_media))
                == crate::settings::CallMedia::Pause,
            call_media: crate::settings::normalize_call_media(&String::from(&p.call_media)),
            call_media_skip_quiet: p.call_media_skip_quiet,
            exclusive_playback: p.exclusive_playback,
            discord_presence: p.discord_presence,
            discord_cover: p.discord_cover,
            mute_while_watched: p.mute_while_watched,
            boost_phone_speaker: p.boost_phone_speaker,
            pc_screen_resolution: crate::settings::sane_pc_screen_resolution(p.pc_screen_resolution),
            pc_screen_fps: crate::settings::sane_pc_screen_fps(p.pc_screen_fps),
            extra_monitor_follows: p.extra_monitor_follows,
            own_name: String::from(&p.own_name).trim().to_owned(),
            language: String::from(&p.language),
            layout_direction: String::from(&p.layout_direction),
            media_time: String::from(&p.media_time),
            media_view: crate::settings::normalize_media_view(&String::from(&p.media_view)),
            media_layout: crate::settings::normalize_media_layout(&String::from(&p.media_layout)),
            media_show_open_app: p.media_show_open_app,
            media_active_at_bottom: p.media_active_at_bottom,
            media_solid_colour: p.media_solid_colour,
            media_player_order: crate::settings::normalize_media_player_order(&String::from(
                &p.media_player_order,
            )),
            media_player_custom_order: crate::settings::normalize_player_ids(
                serde_json::from_str(&String::from(&p.media_player_custom_order)).unwrap_or_default(),
            ),
            settings_layout: if String::from(&p.settings_layout) == crate::settings::SETTINGS_LAYOUT_ONE_PAGE
            {
                crate::settings::SETTINGS_LAYOUT_ONE_PAGE.into()
            } else {
                crate::settings::SETTINGS_LAYOUT_SIDEBAR.into()
            },
            settings_layout_offer: p.settings_layout_offer && !p.settings_layout_offer_done,
            settings_layout_offer_done: p.settings_layout_offer_done,
            sync_dnd: p.sync_dnd,
            notification_media: crate::settings::normalize_notification_media(&String::from(
                &p.notification_media,
            )),
            own_popup_seconds: crate::settings::normalize_own_popup_seconds(p.own_popup_seconds),
            enter_sends: p.enter_sends,
            enter_sends_asked: p.enter_sends_asked,
            right_click_long_press: p.right_click_long_press,
            mirror_mouse: p.mirror_mouse,
            phone_desktop: p.phone_desktop,
            hide_mirror_toolbar: p.hide_mirror_toolbar,
            mirror_toolbar_bottom: p.mirror_toolbar_bottom,
            mirror_toolbar_left: p.mirror_toolbar_left,
            mirror_toolbar_outside: p.mirror_toolbar_outside,
            mirror_toolbar_layout: crate::settings::MirrorToolbarLayout::parse(&String::from(
                &p.mirror_toolbar_layout,
            )),
            quiet_when_locked: p.quiet_when_locked,
            hold_when_locked: p.hold_when_locked,
            notification_sound: p.notification_sound,
            send_to_menu: p.send_to_menu,
            auto_update: p.auto_update,
            install_updates: p.install_updates,
            daily_count: p.daily_count,
            update_channel: String::from(&p.update_channel),
            battery_alerts: p.battery_alerts,
            disconnect_alerts: p.disconnect_alerts,
            battery_full_threshold: crate::settings::within(
                p.battery_full_threshold,
                &crate::settings::BATTERY_FULL_THRESHOLDS,
            ),
            battery_low_threshold: crate::settings::within(
                p.battery_low_threshold,
                &crate::settings::BATTERY_LOW_THRESHOLDS,
            ),
            phone_sound_buffer_ms: crate::settings::within(
                p.phone_sound_buffer_ms,
                &crate::settings::PHONE_SOUND_BUFFERS_MS,
            ),
            phone_sound_volume: crate::settings::phone_sound_volume(),
            ui_scale: u16::try_from(p.ui_scale).unwrap_or(100),
            text_size: u16::try_from(p.text_size).unwrap_or(100),
            font_family: crate::settings::normalize_font_family(&String::from(&p.font_family)),
            text_rendering: crate::settings::normalize_text_rendering(&String::from(&p.text_rendering)),
            reduce_motion: crate::motion::normalize(&String::from(&p.reduce_motion)).into(),
            phone_picture: crate::settings::normalize_phone_picture(&String::from(&p.phone_picture)),
            keep_screen_off: crate::settings::keep_screen_off_phones(),
            device_nicknames: crate::settings::device_nicknames(),
            pinned_apps: crate::settings::pinned_apps_all(),
            shared_pinned_apps: crate::settings::shared_pinned_apps(),
            hidden_apps: crate::settings::hidden_apps_all(),
            shared_hidden_apps: crate::settings::shared_hidden_apps(),
            app_groups: crate::settings::app_groups_all(),
            apps_hide_off: crate::settings::apps_hide_off_phones(),
            incognito_until: crate::settings::incognito_until(),
            home_layouts: crate::settings::home_layouts_all(),
            rail_devices: crate::settings::rail_devices(),
            rail_pages: crate::settings::rail_pages(),
            hidden_rail_pages: crate::settings::hidden_rail_pages(),
            shelf_device: crate::settings::shelf_device(),
            shelf_controls: serde_json::from_str(&String::from(&p.shelf_controls)).unwrap_or_default(),
            shelf_geometry: serde_json::from_str(&String::from(&p.shelf_geometry)).unwrap_or_default(),
            start_with_windows: p.start_choice,
            recordings_folder: p.custom_recordings_folder.clone(),
            recordings_format: RecordingFormat::from_str_lossy(&String::from(&p.recordings_format)),
            webcam_phone: crate::webcam::selected_phone().map(|d| d.to_string()),
            webcam_height: crate::webcam::height(),
            webcam_mirror: crate::webcam::mirror(),
            webcam_torch: crate::webcam::torch(),
            webcam_auto_start: crate::webcam::auto_start(),
            webcam_camera: crate::webcam::camera().to_owned(),
            webcam_source: crate::webcam::source().as_str().to_owned(),
            webcam_file: crate::webcam::video_file(),
            phone_mic_output: crate::phone_mic::chosen_output(),
            phone_mic_phone: crate::phone_mic::chosen_phone().map(|phone| phone.to_string()),
            phone_mic_gain: crate::phone_mic::gain(),
            phone_mic_auto_start: crate::phone_mic::auto_start(),
            call_mic: crate::call_audio::chosen_mic(),
            call_speaker: crate::call_output::chosen_id(),
            timeline_retention_days: p.timeline_retention_days.max(0) as u32,
            chat_retention_days: p.chat_retention_days.max(0) as u32,
            start_empty: crate::settings::normalize_start_empty(&String::from(&p.start_empty)),
            continuity_photo_hotkey: String::from(&p.continuity_photo_hotkey),
            continuity_scan_hotkey: String::from(&p.continuity_scan_hotkey),
            command_palette_hotkey: String::from(&p.command_palette_hotkey),
            shelf_hotkey: String::from(&p.shelf_hotkey),
            type_otp_hotkey_on: p.type_otp_hotkey_on,
            type_otp_hotkey: String::from(&p.type_otp_hotkey).trim().to_owned(),
            beside_switch_hotkey: String::from(&p.beside_switch_hotkey),
            beside_left_hotkey: String::from(&p.beside_left_hotkey),
            beside_right_hotkey: String::from(&p.beside_right_hotkey),
            beside_top_hotkey: String::from(&p.beside_top_hotkey),
            mouse_stays_hotkey: String::from(&p.mouse_stays_hotkey),
            lock_phone_hotkey: String::from(&p.lock_phone_hotkey),
            mirror_back_hotkey: String::from(&p.mirror_back_hotkey),
            mirror_home_hotkey: String::from(&p.mirror_home_hotkey),
            mirror_recents_hotkey: String::from(&p.mirror_recents_hotkey),
            mirror_notifications_hotkey: String::from(&p.mirror_notifications_hotkey),
            agent_access_enabled: p.agent_access_enabled,
            agent_read_only: p.agent_read_only,
            local_api_enabled: p.local_api_enabled,
            local_api_port: u16::try_from(p.local_api_port)
                .ok()
                .filter(|&port| port > 0)
                .unwrap_or(crate::settings::DEFAULT_LOCAL_API_PORT),
            local_api_private: p.local_api_private,
            clipboard_auto_copy_received_files: p.clipboard_auto_copy_received_files,
            open_shared_files: p.open_shared_files,
            received_folder: crate::settings::received_folder(),
            phones_folder: crate::settings::phones_folder(),
            screen_edge_drop: p.screen_edge_drop,
            screen_edge_drop_side: match String::from(&p.screen_edge_drop_side).as_str() {
                side if side.eq_ignore_ascii_case("left") => "left".to_owned(),
                _ => "right".to_owned(),
            },
            sync_wifi_only: p.sync_wifi_only,
            sync_passwords: p.sync_passwords,
            smaller_copied_photo_png: p.smaller_copied_photo_png,
            clipboard_excluded_apps: crate::settings::clipboard_excluded_apps(),
            clipboard_history_excluded_apps: crate::settings::clipboard_history_excluded_apps(),
            keep_popups_paused: p.keep_popups_paused,
            popups_paused: p.keep_popups_paused && crate::notifications::paused(),
            usb_debugging: p.usb_debugging,
            adb_commands: crate::settings::adb_commands(),
            adb_saved_commands: crate::settings::adb_saved_commands(),
            bluetooth_link: p.bluetooth_link,
            notification_history_days: u32::try_from(p.notification_history_days).unwrap_or(1),
            notification_badge_all: p.notification_badge_all,
            mirror_quality: String::from(&p.mirror_quality),
            mirror_fps: crate::settings::sane_mirror_fps(u32::try_from(p.mirror_fps).unwrap_or(60)),
            flow_follow_clipboard: p.flow_follow_clipboard,
            folder_sync_rules: crate::settings::folder_sync_rules(),
            folder_sync_interval_secs: crate::folder_sync::sane_interval_secs(
                u32::try_from(p.folder_sync_interval_secs)
                    .unwrap_or(crate::folder_sync::DEFAULT_INTERVAL_SECS),
            ),
            nectar_island: p.nectar_island,
            nectar_island_calls: p.nectar_island_calls,
            nectar_island_transfers: p.nectar_island_transfers,
            nectar_island_media: p.nectar_island_media,
            nectar_island_notifications: p.nectar_island_notifications,
            nectar_island_edge: crate::settings::normalize_island_edge(&String::from(&p.nectar_island_edge)),
            nectar_island_position: match String::from(&p.nectar_island_position).as_str() {
                side @ ("left" | "right") => side.to_owned(),
                _ => "center".to_owned(),
            },
            nectar_island_look: if String::from(&p.nectar_island_look) == "theme" { "theme" } else { "dark" }
                .to_owned(),
            nectar_island_pc_media: p.nectar_island_pc_media,
            nectar_island_step_aside: p.nectar_island_step_aside,
            nectar_island_show: crate::settings::normalize_island_show(&String::from(&p.nectar_island_show)),
            nectar_island_small: p.nectar_island_small,
            nectar_island_size: u16::try_from(p.nectar_island_size).unwrap_or(100),
            menu_bar_status: p.menu_bar_status,
            automation_rules: crate::settings::automation_rules(),
            // Not what plays now: a phone allowed only once isn't saved.
            stream_pc_audio_to_phone: pc_audio_on,
            pc_audio_phone,
            pc_audio_phones: crate::settings::pc_audio_phones(),
            share_pc_storage: p.share_pc_storage,
            forward_pc_notifications_to_phone: p.forward_pc_notifications_to_phone,
            beside_places,
            beside_left_out: crate::settings::beside_left_out(),
            phone_beside,
            phone_beside_side,
            phone_beside_last: crate::settings::phone_beside_last(),
            hide_cursor_on_phone: p.hide_cursor_on_phone,
            mouse_stays_here: p.mouse_stays_here,
            beside_options: crate::settings::beside_options_all(),
            away_mode: p.away_mode,
            network_interface: p.network_interface.to_string(),
            walkthrough_completed: p.walkthrough_completed,
            walkthrough_step: p.walkthrough_step.clamp(0, 6) as u8,
            whats_new_dismissed: p.whats_new_dismissed,
            seen_new_settings: p.seen_new_settings.clone(),
            hive_invite_dismissed: p.hive_invite_dismissed,
            star_prompt_done: p.star_prompt_done,
            star_prompt_updated: p.star_prompt_updated,
            star_prompt_minutes: p.star_prompt_minutes.max(0) as u32,
            community_prompt_done: p.community_prompt_done,
            community_prompt_due: p.community_prompt_due,
            community_prompt_count: p.community_prompt_count.max(0) as u32,
            community_prompt_at: p.community_prompt_at,
            obs_port: crate::settings::obs_settings().0,
            obs_password: crate::settings::obs_settings().1,
            window_screen: win_screen,
            window_x: win_x,
            window_y: win_y,
            window_width: win_w,
            window_height: win_h,
            window_maximized: win_max,
            hide_from_screen_capture: p.hide_from_screen_capture,
            ring_sound: p.ring_sound.clone(),
            clear_photo_thumbnails_on_disconnect: p.clear_photo_thumbnails_on_disconnect,
            iphone_photos_as_jpeg: p.iphone_photos_as_jpeg,
            // Kept in the file; saving from here leaves them alone.
            import_later: Default::default(),
            newer: Default::default(),
        }
    }

    /// Saves what changed since the last save, in the background.
    fn save(mut self: Pin<&mut Self>) {
        let settings = self.current_settings();
        let base = self.as_mut().rust_mut().saved_base.replace(settings.clone());
        crate::settings::save_changes(
            &core_host::host().data_dir,
            base.as_ref(),
            &settings,
            preferences_saved,
        );
    }
}

#[cfg(test)]
mod tests;
