// SPDX-License-Identifier: GPL-3.0-or-later
//! `Preferences` and `DeckController`: the app's look, behavior and PC-owned Deck.

#![allow(clippy::too_many_arguments)]

use crate::i18n::tr;
use std::{
    path::PathBuf,
    pin::Pin,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QUrl};

use crate::{
    core_host, home_layout,
    settings::{ColorMode, RecordingFormat, Settings, Theme},
};

pub use super::deck::DeckControllerRust;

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
        #[qproperty(bool, close_to_tray)]
        /// The user has said what closing the window does; the first close
        /// asks until then (#814).
        #[qproperty(bool, close_choice_made)]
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
        /// What left-clicking the media tray icon does (a `TrayClickAction` key, #1100).
        #[qproperty(QString, media_tray_left_click, cxx_name = "mediaTrayLeftClick")]
        /// What double-clicking the media tray icon does (a `TrayClickAction` key).
        #[qproperty(QString, media_tray_double_click, cxx_name = "mediaTrayDoubleClick")]
        /// What middle-clicking the media tray icon does (a `TrayClickAction` key).
        #[qproperty(QString, media_tray_middle_click, cxx_name = "mediaTrayMiddleClick")]
        /// What a middle double-click on the media tray icon does (a `TrayClickAction` key).
        #[qproperty(QString, media_tray_middle_double_click, cxx_name = "mediaTrayMiddleDoubleClick")]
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
        /// Mute this PC while a phone plays its sound (#1082): Stream PC audio
        /// to phone, Play on phone or Sound on phone.
        #[qproperty(bool, mute_while_watched, cxx_name = "muteWhileWatched")]
        #[qproperty(i32, pc_screen_resolution)]
        #[qproperty(i32, pc_screen_fps, cxx_name = "pcScreenFps")]
        /// This PC's name on other devices, or "" for its hostname (#648).
        #[qproperty(QString, own_name, cxx_name = "ownName")]
        /// The app's language: "" for the system's, "en", "zh_CN".
        #[qproperty(QString, language)]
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
        #[qproperty(bool, sync_dnd)]
        /// Wherever this PC types on the phone, Enter sends and Shift+Enter or
        /// Ctrl+Enter makes a new line.
        #[qproperty(bool, enter_sends)]
        /// In mirroring and app windows, right-click is a long press instead of Back.
        #[qproperty(bool, right_click_long_press)]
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
        /// Goes up when an app is pinned or unpinned, so Apps reads the pins again.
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
        /// How big the app draws, in percent. Takes effect after a restart.
        #[qproperty(i32, ui_scale)]
        /// How big text draws, in percent, on top of `ui_scale` (#733): 100, 112 or 125.
        #[qproperty(i32, text_size, cxx_name = "textSize")]
        /// The app's font (#733): "" for the theme's, "system", or a family name.
        #[qproperty(QString, font_family, cxx_name = "fontFamily")]
        /// How text is drawn (#785): "auto", "sharp" or "smooth".
        #[qproperty(QString, text_rendering, cxx_name = "textRendering")]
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
        /// Timeline retention in days (`0` means keep up to 5,000 entries regardless of age).
        #[qproperty(i32, timeline_retention_days)]
        /// Chat notes on this PC are deleted after this many days (`0`: off,
        /// only the timeline's limits apply).
        #[qproperty(i32, chat_retention_days)]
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
        /// The phone beside this PC for the mouse to go over to (#107), by device ID; empty: none.
        #[qproperty(QString, phone_beside)]
        /// Which side it's on: "left" or "right".
        #[qproperty(QString, phone_beside_side)]
        /// Hide the PC's cursor while its mouse is on the device beside it (#1329).
        #[qproperty(bool, hide_cursor_on_phone, cxx_name = "hideCursorOnPhone")]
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
        /// Briefly shows the active Beside this PC crossing zone on screen (#1462).
        #[qinvokable]
        #[cxx_name = "previewBesideZone"]
        fn preview_beside_zone(self: Pin<&mut Preferences>);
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
        /// Where a phone folder could go on this PC (the user's Pictures,
        /// Music, Videos or Documents), for the Add folder sheet.
        #[qinvokable]
        #[cxx_name = "suggestedSyncFolder"]
        fn suggested_sync_folder(self: &Preferences, phone_folder: &QString) -> QString;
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
        /// `base` with the phone folder's name added, for "Keep each folder's name".
        #[qinvokable]
        #[cxx_name = "pcFolderKeepingName"]
        fn pc_folder_keeping_name(self: &Preferences, base: &QString, phone_folder: &QString) -> QString;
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
        fn beside_zone_preview_requested(self: Pin<&mut Preferences>);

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
    close_to_tray: bool,
    close_choice_made: bool,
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
    media_tray_left_click: QString,
    media_tray_double_click: QString,
    media_tray_middle_click: QString,
    media_tray_middle_double_click: QString,
    detailed_log: bool,
    local_contacts_system: bool,
    auto_clipboard: bool,
    clipboard_history: bool,
    clipboard_move_to_top: bool,
    offline_clipboard_retry: QString,
    suggest_clipboard_actions: bool,
    auto_copy_otp: bool,
    open_notifications_in_app: bool,
    clear_copied_otp: bool,
    mark_read_on_phone: bool,
    show_chat_apps_in_messages: bool,
    call_media: QString,
    call_media_skip_quiet: bool,
    exclusive_playback: bool,
    discord_presence: bool,
    mute_while_watched: bool,
    pc_screen_resolution: i32,
    pc_screen_fps: i32,
    own_name: QString,
    language: QString,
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
    enter_sends: bool,
    right_click_long_press: bool,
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
    ui_scale: i32,
    text_size: i32,
    font_family: QString,
    text_rendering: QString,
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
    received_folder_is_default: bool,
    received_folder_unavailable: bool,
    timeline_retention_days: i32,
    chat_retention_days: i32,
    continuity_photo_hotkey: QString,
    continuity_scan_hotkey: QString,
    command_palette_hotkey: QString,
    shelf_hotkey: QString,
    shelf_controls: QString,
    shelf_geometry: QString,
    type_otp_hotkey_on: bool,
    type_otp_hotkey: QString,
    agent_access_enabled: bool,
    agent_read_only: bool,
    local_api_enabled: bool,
    local_api_port: i32,
    local_api_private: bool,
    local_api_token_path: QString,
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
    phone_beside: QString,
    phone_beside_side: QString,
    hide_cursor_on_phone: bool,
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
    /// What the user chose (`start_with_windows` shows the default until then).
    start_choice: Option<bool>,
    /// A value `start_with_windows` is put back to after the system refused
    /// the change: shown and saved, not applied again.
    start_put_back: Option<bool>,
    /// Custom recordings folder if chosen (`None` means default).
    custom_recordings_folder: Option<PathBuf>,
    /// The picked ring sound (`None` means the default sound).
    ring_sound: Option<PathBuf>,
}

impl cxx_qt::Initialize for qobject::Preferences {
    fn initialize(mut self: Pin<&mut Self>) {
        let settings = Settings::load(&core_host::host().data_dir);
        settings.apply_runtime();
        self.as_mut().set_theme(QString::from(settings.theme.name()));
        self.as_mut().set_seed(QString::from(&settings.seed));
        self.as_mut().set_color_mode(QString::from(match settings.color_mode {
            ColorMode::System => "system",
            ColorMode::Light => "light",
            ColorMode::Dark => "dark",
        }));
        self.as_mut().set_amoled(settings.amoled);
        self.as_mut().set_backdrop(settings.backdrop);
        self.as_mut().set_fluent_backdrop(QString::from(&settings.fluent_backdrop));
        self.as_mut().set_comb_motion(settings.comb_motion);
        self.as_mut().set_close_to_tray(settings.close_to_tray);
        self.as_mut().set_close_choice_made(settings.close_choice_made);
        self.as_mut().set_tray_one_colour(settings.tray_one_colour);
        self.as_mut().set_tray_left_click(QString::from(&settings.tray_left_click));
        self.as_mut().set_tray_double_click(QString::from(&settings.tray_double_click));
        self.as_mut().set_tray_middle_click(QString::from(&settings.tray_middle_click));
        self.as_mut().set_tray_middle_double_click(QString::from(&settings.tray_middle_double_click));
        self.as_mut().set_tray_wheel(QString::from(&settings.tray_wheel));
        self.as_mut().set_tray_hover(QString::from(&settings.tray_hover));
        self.as_mut().set_media_tray(settings.media_tray);
        self.as_mut().set_media_tray_keep(settings.media_tray_keep);
        self.as_mut().set_media_tray_hover(QString::from(&settings.media_tray_hover));
        self.as_mut().set_media_tray_left_click(QString::from(&settings.media_tray_left_click));
        self.as_mut().set_media_tray_double_click(QString::from(&settings.media_tray_double_click));
        self.as_mut().set_media_tray_middle_click(QString::from(&settings.media_tray_middle_click));
        self.as_mut()
            .set_media_tray_middle_double_click(QString::from(&settings.media_tray_middle_double_click));
        self.as_mut().set_detailed_log(settings.detailed_log);
        self.as_mut().set_local_contacts_system(settings.local_contacts_system);
        self.as_mut().set_auto_clipboard(settings.auto_clipboard);
        crate::clipboard::set_auto_send(settings.auto_clipboard);
        self.as_mut().set_clipboard_history(settings.clipboard_history);
        crate::clipboard::set_history_enabled(settings.clipboard_history);
        self.as_mut().set_clipboard_move_to_top(settings.clipboard_move_to_top);
        crate::clipboard::set_move_to_top(settings.clipboard_move_to_top);
        let offline_retry =
            crate::settings::normalize_offline_clipboard_retry(&settings.offline_clipboard_retry);
        self.as_mut().set_offline_clipboard_retry(QString::from(offline_retry));
        crate::clipboard::set_offline_retry(offline_retry);
        self.as_mut().set_suggest_clipboard_actions(settings.suggest_clipboard_actions);
        crate::clipboard::set_suggest_actions(settings.suggest_clipboard_actions);
        self.as_mut().set_auto_copy_otp(settings.auto_copy_otp);
        crate::notifications::set_auto_copy_otp(settings.auto_copy_otp);
        self.as_mut().set_open_notifications_in_app(settings.open_notifications_in_app);
        crate::notifications::set_open_in_app(settings.open_notifications_in_app);
        self.as_mut().set_clear_copied_otp(settings.clear_copied_otp);
        crate::otp::set_clear_copied(settings.clear_copied_otp);
        self.as_mut().set_mark_read_on_phone(settings.mark_read_on_phone);
        crate::messages::set_mark_read_on_phone(settings.mark_read_on_phone);
        self.as_mut().set_show_chat_apps_in_messages(settings.show_chat_apps_in_messages);
        crate::messages::set_show_chat_apps(settings.show_chat_apps_in_messages);
        self.as_mut().set_call_media(QString::from(&settings.call_media));
        self.as_mut().set_call_media_skip_quiet(settings.call_media_skip_quiet);
        self.as_mut().set_exclusive_playback(settings.exclusive_playback);
        crate::media::set_exclusive_playback(settings.exclusive_playback);
        self.as_mut().set_discord_presence(settings.discord_presence);
        crate::discord_presence::set_enabled(settings.discord_presence);
        self.as_mut().set_mute_while_watched(settings.mute_while_watched);
        self.as_mut().set_pc_screen_resolution(crate::settings::sane_pc_screen_resolution(
            settings.pc_screen_resolution,
        ));
        self.as_mut().set_pc_screen_fps(crate::settings::sane_pc_screen_fps(settings.pc_screen_fps));
        self.as_mut().set_own_name(QString::from(&settings.own_name));
        self.as_mut().set_language(QString::from(&settings.language));
        let shown = crate::i18n::effective(&settings.language);
        self.as_mut().set_default_native_text(crate::i18n::native_text_here(
            "auto",
            &shown,
            settings.theme.name(),
        ));
        self.as_mut().set_ui_language(QString::from(&shown));
        self.as_mut().set_media_time(QString::from(&settings.media_time));
        self.as_mut().set_media_view(QString::from(&settings.media_view));
        self.as_mut().set_media_layout(QString::from(&settings.media_layout));
        self.as_mut().set_media_show_open_app(settings.media_show_open_app);
        self.as_mut().set_media_active_at_bottom(settings.media_active_at_bottom);
        self.as_mut().set_media_solid_colour(settings.media_solid_colour);
        self.as_mut().set_media_player_order(QString::from(&settings.media_player_order));
        let custom_order =
            serde_json::to_string(&settings.media_player_custom_order).unwrap_or_else(|_| "[]".into());
        self.as_mut().set_media_player_custom_order(QString::from(&custom_order));
        self.as_mut().set_settings_layout(QString::from(&settings.settings_layout));
        self.as_mut().set_settings_layout_offer(settings.settings_layout_offer);
        self.as_mut().rust_mut().settings_layout_offer_done = settings.settings_layout_offer_done;
        crate::pc_mute::set_wanted(settings.mute_while_watched);
        crate::calls::set_call_media(&settings.call_media, settings.call_media_skip_quiet);
        self.as_mut().set_sync_dnd(settings.sync_dnd);
        self.as_mut().set_notification_media(QString::from(&settings.notification_media));
        crate::media_interruptions::set_notification_media(&settings.notification_media);
        crate::notifications::set_sync_dnd(settings.sync_dnd);
        self.as_mut().set_enter_sends(settings.enter_sends);
        self.as_mut().set_right_click_long_press(settings.right_click_long_press);
        self.as_mut().set_hide_mirror_toolbar(settings.hide_mirror_toolbar);
        self.as_mut().set_mirror_toolbar_bottom(settings.mirror_toolbar_bottom);
        self.as_mut().set_mirror_toolbar_left(settings.mirror_toolbar_left);
        self.as_mut().set_mirror_toolbar_outside(settings.mirror_toolbar_outside);
        self.as_mut().set_mirror_toolbar_layout(QString::from(settings.mirror_toolbar_layout.name()));
        self.as_mut().set_quiet_when_locked(settings.quiet_when_locked);
        crate::notifications::set_quiet_when_locked(settings.quiet_when_locked);
        self.as_mut().set_hold_when_locked(settings.hold_when_locked);
        crate::notifications::set_hold_when_locked(settings.hold_when_locked);
        self.as_mut().set_notification_sound(settings.notification_sound);
        self.as_mut().set_send_to_menu(settings.send_to_menu);
        self.as_mut().set_auto_update(settings.auto_update);
        self.as_mut().set_install_updates(settings.install_updates);
        self.as_mut().set_daily_count(settings.daily_count);
        // Shown as the channel in use, whether picked or the build's own.
        let channel =
            crate::version::Channel::parse(&settings.update_channel).unwrap_or_else(crate::updater::channel);
        self.as_mut().set_update_channel(QString::from(channel.as_str()));
        self.as_mut().set_battery_alerts(settings.battery_alerts);
        self.as_mut().set_disconnect_alerts(settings.disconnect_alerts);
        crate::disconnect_alerts::set_enabled(settings.disconnect_alerts);
        self.as_mut().set_battery_full_threshold(i32::from(settings.battery_full_threshold));
        self.as_mut().set_battery_low_threshold(i32::from(settings.battery_low_threshold));
        self.as_mut().set_phone_sound_buffer_ms(i32::from(settings.phone_sound_buffer_ms));
        self.as_mut().set_ui_scale(i32::from(settings.ui_scale));
        self.as_mut().set_text_size(i32::from(settings.text_size));
        // A face picked before the list showed families only is its family (#733).
        let font_family =
            crate::fonts::family_of(&settings.font_family, crate::bridge::native::ffi::font_family_installed);
        self.as_mut().set_font_family(QString::from(&font_family));
        self.as_mut().set_text_rendering(QString::from(&settings.text_rendering));
        self.as_mut().set_phone_picture(QString::from(&settings.phone_picture));
        crate::phone_picture::set_mode(&settings.phone_picture);
        self.as_mut().set_system_font(QString::from(&crate::bridge::native::ffi::system_ui_font()));
        self.as_mut().set_rail_devices(rail_devices_json(&settings.rail_devices));
        self.as_mut().set_rail_pages(rail_pages_json(&settings.rail_pages));
        self.as_mut().set_rail_pages_custom(!crate::settings::is_default_rail_pages(&settings.rail_pages));
        let start_effective = crate::startup::effective(settings.start_with_windows);
        self.as_mut().set_start_with_windows(start_effective);
        self.as_mut().rust_mut().start_choice = settings.start_with_windows;
        let effective_folder = crate::recordings::effective_folder(settings.recordings_folder.as_deref());
        self.as_mut().set_recordings_folder(QString::from(&effective_folder.to_string_lossy().into_owned()));
        self.as_mut().set_recordings_folder_is_default(settings.recordings_folder.is_none());
        self.as_mut().rust_mut().custom_recordings_folder = settings.recordings_folder.clone();
        self.as_mut().set_recordings_format(QString::from(settings.recordings_format.as_str()));
        self.as_mut().show_ring_sound(settings.ring_sound.clone());
        self.as_mut().show_received_folder();
        self.as_mut()
            .set_timeline_retention_days(i32::try_from(settings.timeline_retention_days).unwrap_or(i32::MAX));
        self.as_mut()
            .set_chat_retention_days(i32::try_from(settings.chat_retention_days).unwrap_or(i32::MAX));
        self.as_mut().set_continuity_photo_hotkey(QString::from(&settings.continuity_photo_hotkey));
        self.as_mut().set_continuity_scan_hotkey(QString::from(&settings.continuity_scan_hotkey));
        self.as_mut().set_command_palette_hotkey(QString::from(&settings.command_palette_hotkey));
        self.as_mut().set_shelf_hotkey(QString::from(&settings.shelf_hotkey));
        self.as_mut().set_shelf_controls(QString::from(
            &serde_json::to_string(&settings.shelf_controls).unwrap_or_default(),
        ));
        self.as_mut().set_shelf_geometry(QString::from(
            &serde_json::to_string(&settings.shelf_geometry).unwrap_or_default(),
        ));
        self.as_mut().set_type_otp_hotkey_on(settings.type_otp_hotkey_on);
        self.as_mut().set_type_otp_hotkey(QString::from(&settings.type_otp_hotkey));
        crate::otp::set_type_shortcut(settings.type_otp_hotkey_on, &settings.type_otp_hotkey);
        self.as_mut().set_agent_access_enabled(settings.agent_access_enabled);
        self.as_mut().set_agent_read_only(settings.agent_read_only);
        self.as_mut().set_local_api_enabled(settings.local_api_enabled);
        self.as_mut().set_local_api_port(i32::from(settings.local_api_port));
        self.as_mut().set_local_api_private(settings.local_api_private);
        let token_path = crate::local_api::token_file_path();
        self.as_mut().set_local_api_token_path(QString::from(&token_path.to_string_lossy().into_owned()));
        self.as_mut().set_clipboard_auto_copy_received_files(settings.clipboard_auto_copy_received_files);
        self.as_mut().set_open_shared_files(settings.open_shared_files);
        self.as_mut().set_screen_edge_drop(settings.screen_edge_drop);
        self.as_mut().set_screen_edge_drop_side(QString::from(&settings.screen_edge_drop_side));
        self.as_mut().set_sync_wifi_only(settings.sync_wifi_only);
        self.as_mut().set_folder_sync_interval_secs(crate::folder_sync::sane_interval_secs(
            settings.folder_sync_interval_secs,
        ) as i32);
        self.as_mut().set_sync_passwords(settings.sync_passwords);
        self.as_mut().set_smaller_copied_photo_png(settings.smaller_copied_photo_png);
        self.as_mut().set_clipboard_excluded_apps_supported(cfg!(windows));
        self.as_mut().set_clipboard_excluded_apps(clipboard_excluded_apps_json(
            &settings.clipboard_excluded_apps,
            &settings.clipboard_history_excluded_apps,
            false,
        ));
        self.as_mut().set_keep_popups_paused(settings.keep_popups_paused);
        self.as_mut().set_usb_debugging(settings.usb_debugging);
        self.as_mut().set_bluetooth_link(settings.bluetooth_link);
        self.as_mut().set_notification_history_days(settings.notification_history_days as i32);
        self.as_mut().set_notification_badge_all(settings.notification_badge_all);
        self.as_mut().set_mirror_quality(QString::from(crate::settings::mirror_quality().name()));
        self.as_mut().set_mirror_fps(crate::settings::sane_mirror_fps(settings.mirror_fps) as i32);
        self.as_mut().set_flow_follow_clipboard(settings.flow_follow_clipboard);
        self.as_mut().set_nectar_island(settings.nectar_island);
        self.as_mut().set_nectar_island_calls(settings.nectar_island_calls);
        self.as_mut().set_nectar_island_transfers(settings.nectar_island_transfers);
        self.as_mut().set_nectar_island_media(settings.nectar_island_media);
        self.as_mut().set_nectar_island_notifications(settings.nectar_island_notifications);
        self.as_mut().set_nectar_island_edge(QString::from(&settings.nectar_island_edge));
        self.as_mut().set_nectar_island_position(QString::from(&settings.nectar_island_position));
        self.as_mut().set_nectar_island_look(QString::from(&settings.nectar_island_look));
        self.as_mut().set_nectar_island_pc_media(settings.nectar_island_pc_media);
        self.as_mut().set_nectar_island_step_aside(settings.nectar_island_step_aside);
        self.as_mut().set_nectar_island_show(QString::from(&settings.nectar_island_show));
        self.as_mut().set_nectar_island_small(settings.nectar_island_small);
        self.as_mut().set_nectar_island_size(i32::from(settings.nectar_island_size));
        self.as_mut().set_menu_bar_status(settings.menu_bar_status);
        self.as_mut().set_stream_pc_audio_to_phone(settings.stream_pc_audio_to_phone);
        self.as_mut().set_share_pc_storage(settings.share_pc_storage);
        self.as_mut().set_forward_pc_notifications_to_phone(settings.forward_pc_notifications_to_phone);
        self.as_mut().set_phone_beside(QString::from(&settings.phone_beside));
        self.as_mut().set_phone_beside_side(QString::from(&settings.phone_beside_side));
        self.as_mut().set_hide_cursor_on_phone(settings.hide_cursor_on_phone);
        self.as_mut().set_beside_options(QString::from(
            &serde_json::to_string(&settings.beside_options).unwrap_or_else(|_| "{}".into()),
        ));
        self.as_mut().set_away_mode(settings.away_mode);
        self.as_mut().set_network_interface(QString::from(&settings.network_interface));
        self.as_mut().set_walkthrough_completed(settings.walkthrough_completed);
        self.as_mut().set_walkthrough_step(i32::from(settings.walkthrough_step.min(6)));
        self.as_mut().set_whats_new_dismissed(settings.whats_new_dismissed);
        self.as_mut().rust_mut().seen_new_settings = settings.seen_new_settings.clone();
        self.as_mut()
            .set_new_settings(QString::from(&crate::new_settings::json(&settings.seen_new_settings)));
        self.as_mut().set_hive_invite_dismissed(settings.hive_invite_dismissed);
        self.as_mut().set_star_prompt_done(settings.star_prompt_done);
        self.as_mut().set_star_prompt_updated(settings.star_prompt_updated);
        self.as_mut().set_star_prompt_minutes(settings.star_prompt_minutes.min(i32::MAX as u32) as i32);
        self.as_mut().set_community_prompt_done(settings.community_prompt_done);
        self.as_mut().set_community_prompt_due(settings.community_prompt_due);
        self.as_mut().set_community_prompt_count(settings.community_prompt_count.min(100) as i32);
        self.as_mut().rust_mut().community_prompt_at = settings.community_prompt_at;
        let folder_rules_json =
            serde_json::to_string(&settings.folder_sync_rules).unwrap_or_else(|_| "[]".into());
        self.as_mut().set_folder_sync_rules_json(QString::from(&folder_rules_json));
        let automation_rules_json =
            serde_json::to_string(&settings.automation_rules).unwrap_or_else(|_| "[]".into());
        self.as_mut().set_automation_rules_json(QString::from(&automation_rules_json));
        self.as_mut().set_window_screen(QString::from(settings.window_screen.as_deref().unwrap_or("")));
        self.as_mut().set_has_window_position(settings.window_x.is_some() && settings.window_y.is_some());
        self.as_mut().set_window_x(settings.window_x.unwrap_or(0));
        self.as_mut().set_window_y(settings.window_y.unwrap_or(0));
        self.as_mut().set_window_width(settings.window_width as i32);
        self.as_mut().set_window_height(settings.window_height as i32);
        self.as_mut().set_window_maximized(settings.window_maximized);
        self.as_mut().set_hide_from_screen_capture_supported(
            crate::bridge::native::ffi::hide_from_screen_capture_supported(),
        );
        self.as_mut().set_hide_from_screen_capture(settings.hide_from_screen_capture);
        self.as_mut().set_clear_photo_thumbnails_on_disconnect(settings.clear_photo_thumbnails_on_disconnect);
        crate::platform::tray::update_hotkeys(
            &settings.continuity_photo_hotkey,
            &settings.continuity_scan_hotkey,
            &settings.command_palette_hotkey,
            &settings.shelf_hotkey,
        );
        crate::recordings::init(&settings);

        // Save after any change (connected after loading, so loading doesn't
        // rewrite the file).
        self.as_mut()
            .on_theme_changed(|mut p| {
                let theme = String::from(&p.theme);
                let language = String::from(&p.ui_language);
                crate::i18n::apply_text_rendering(&String::from(&p.text_rendering), &language, &theme);
                p.as_mut().set_default_native_text(crate::i18n::native_text_here("auto", &language, &theme));
                p.save();
            })
            .release();
        self.as_mut().on_seed_changed(|p| p.save()).release();
        self.as_mut().on_color_mode_changed(|p| p.save()).release();
        self.as_mut().on_amoled_changed(|p| p.save()).release();
        self.as_mut().on_backdrop_changed(|p| p.save()).release();
        self.as_mut().on_fluent_backdrop_changed(|p| p.save()).release();
        self.as_mut().on_comb_motion_changed(|p| p.save()).release();
        self.as_mut().on_media_time_changed(|p| p.save()).release();
        self.as_mut().on_media_view_changed(|p| p.save()).release();
        self.as_mut().on_media_layout_changed(|p| p.save()).release();
        self.as_mut().on_media_show_open_app_changed(|p| p.save()).release();
        self.as_mut().on_media_active_at_bottom_changed(|p| p.save()).release();
        self.as_mut().on_media_solid_colour_changed(|p| p.save()).release();
        self.as_mut().on_media_player_order_changed(|p| p.save()).release();
        self.as_mut().on_media_player_custom_order_changed(|p| p.save()).release();
        self.as_mut().on_settings_layout_changed(|p| p.save()).release();
        self.as_mut().on_close_to_tray_changed(|p| p.save()).release();
        self.as_mut().on_close_choice_made_changed(|p| p.save()).release();
        self.as_mut()
            .on_tray_one_colour_changed(|p| {
                #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
                crate::platform::tray::set_one_colour(p.tray_one_colour);
                p.save();
            })
            .release();
        self.as_mut()
            .on_tray_left_click_changed(|p| {
                crate::settings::set_tray_left_click(&String::from(&p.tray_left_click));
                p.save();
            })
            .release();
        self.as_mut()
            .on_tray_double_click_changed(|p| {
                crate::settings::set_tray_double_click(&String::from(&p.tray_double_click));
                p.save();
            })
            .release();
        self.as_mut()
            .on_tray_middle_click_changed(|p| {
                crate::settings::set_tray_middle_click(&String::from(&p.tray_middle_click));
                p.save();
            })
            .release();
        self.as_mut()
            .on_tray_middle_double_click_changed(|p| {
                crate::settings::set_tray_middle_double_click(&String::from(&p.tray_middle_double_click));
                p.save();
            })
            .release();
        self.as_mut()
            .on_tray_wheel_changed(|p| {
                crate::settings::set_tray_wheel(&String::from(&p.tray_wheel));
                p.save();
            })
            .release();
        self.as_mut()
            .on_tray_hover_changed(|p| {
                crate::settings::set_tray_hover(&String::from(&p.tray_hover));
                p.save();
            })
            .release();
        self.as_mut()
            .on_media_tray_changed(|p| {
                crate::settings::set_media_tray(p.media_tray, p.media_tray_keep);
                p.save();
            })
            .release();
        self.as_mut()
            .on_media_tray_keep_changed(|p| {
                crate::settings::set_media_tray(p.media_tray, p.media_tray_keep);
                p.save();
            })
            .release();
        self.as_mut()
            .on_media_tray_hover_changed(|p| {
                crate::settings::set_media_tray_hover(&String::from(&p.media_tray_hover));
                p.save();
            })
            .release();
        self.as_mut()
            .on_media_tray_left_click_changed(|p| {
                crate::settings::set_media_tray_left_click(&String::from(&p.media_tray_left_click));
                p.save();
            })
            .release();
        self.as_mut()
            .on_media_tray_double_click_changed(|p| {
                crate::settings::set_media_tray_double_click(&String::from(&p.media_tray_double_click));
                p.save();
            })
            .release();
        self.as_mut()
            .on_media_tray_middle_click_changed(|p| {
                crate::settings::set_media_tray_middle_click(&String::from(&p.media_tray_middle_click));
                p.save();
            })
            .release();
        self.as_mut()
            .on_media_tray_middle_double_click_changed(|p| {
                crate::settings::set_media_tray_middle_double_click(&String::from(
                    &p.media_tray_middle_double_click,
                ));
                p.save();
            })
            .release();
        self.as_mut()
            .on_detailed_log_changed(|p| {
                crate::logging::set_detailed(p.detailed_log);
                p.save();
            })
            .release();
        self.as_mut()
            .on_local_contacts_system_changed(|p| {
                crate::local_contacts::configure(p.local_contacts_system);
                p.save();
            })
            .release();
        self.as_mut()
            .on_auto_clipboard_changed(|p| {
                crate::clipboard::set_auto_send(p.auto_clipboard);
                p.save();
            })
            .release();
        self.as_mut()
            .on_clipboard_history_changed(|p| {
                crate::clipboard::set_history_enabled(p.clipboard_history);
                p.save();
            })
            .release();
        self.as_mut()
            .on_clipboard_move_to_top_changed(|p| {
                crate::clipboard::set_move_to_top(p.clipboard_move_to_top);
                p.save();
            })
            .release();
        self.as_mut()
            .on_offline_clipboard_retry_changed(|mut p| {
                let raw = String::from(&p.offline_clipboard_retry);
                let normalized = crate::settings::normalize_offline_clipboard_retry(&raw);
                if raw != normalized {
                    p.as_mut().set_offline_clipboard_retry(QString::from(normalized));
                    return;
                }
                crate::clipboard::set_offline_retry(normalized);
                p.save();
            })
            .release();
        self.as_mut()
            .on_suggest_clipboard_actions_changed(|p| {
                crate::clipboard::set_suggest_actions(p.suggest_clipboard_actions);
                p.save();
            })
            .release();
        self.as_mut()
            .on_auto_copy_otp_changed(|p| {
                crate::notifications::set_auto_copy_otp(p.auto_copy_otp);
                p.save();
            })
            .release();
        self.as_mut()
            .on_open_notifications_in_app_changed(|p| {
                crate::notifications::set_open_in_app(p.open_notifications_in_app);
                p.save();
            })
            .release();
        self.as_mut()
            .on_clear_copied_otp_changed(|p| {
                crate::otp::set_clear_copied(p.clear_copied_otp);
                p.save();
            })
            .release();
        self.as_mut()
            .on_type_otp_hotkey_on_changed(|p| {
                crate::otp::set_type_shortcut(p.type_otp_hotkey_on, &String::from(&p.type_otp_hotkey));
                p.save();
            })
            .release();
        self.as_mut()
            .on_type_otp_hotkey_changed(|p| {
                crate::otp::set_type_shortcut(p.type_otp_hotkey_on, &String::from(&p.type_otp_hotkey));
                p.save();
            })
            .release();
        self.as_mut()
            .on_mark_read_on_phone_changed(|p| {
                crate::messages::set_mark_read_on_phone(p.mark_read_on_phone);
                p.save();
            })
            .release();
        self.as_mut()
            .on_show_chat_apps_in_messages_changed(|p| {
                crate::messages::set_show_chat_apps(p.show_chat_apps_in_messages);
                p.save();
            })
            .release();
        self.as_mut()
            .on_language_changed(|mut p| {
                let shown = crate::i18n::install(&String::from(&p.language));
                let theme = String::from(&p.theme);
                crate::i18n::apply_text_rendering(&String::from(&p.text_rendering), &shown, &theme);
                p.as_mut().set_default_native_text(crate::i18n::native_text_here("auto", &shown, &theme));
                p.as_mut().set_ui_language(QString::from(&shown));
                p.save();
            })
            .release();
        self.as_mut()
            .on_own_name_changed(|p| {
                crate::settings::set_own_name(String::from(&p.own_name).trim().to_owned());
                crate::core_host::rename_this_pc();
                p.save();
            })
            .release();
        self.as_mut()
            .on_mute_while_watched_changed(|p| {
                crate::pc_mute::set_wanted(p.mute_while_watched);
                p.save();
            })
            .release();
        self.as_mut()
            .on_pc_screen_resolution_changed(|p| {
                crate::settings::set_pc_screen_quality(p.pc_screen_resolution, p.pc_screen_fps);
                p.save();
            })
            .release();
        self.as_mut()
            .on_pc_screen_fps_changed(|p| {
                crate::settings::set_pc_screen_quality(p.pc_screen_resolution, p.pc_screen_fps);
                p.save();
            })
            .release();
        self.as_mut()
            .on_exclusive_playback_changed(|p| {
                crate::media::set_exclusive_playback(p.exclusive_playback);
                p.save();
            })
            .release();
        self.as_mut()
            .on_discord_presence_changed(|p| {
                crate::discord_presence::set_enabled(p.discord_presence);
                p.save();
            })
            .release();
        self.as_mut()
            .on_call_media_changed(|p| {
                crate::calls::set_call_media(&String::from(&p.call_media), p.call_media_skip_quiet);
                p.save();
            })
            .release();
        self.as_mut()
            .on_call_media_skip_quiet_changed(|p| {
                crate::calls::set_call_media(&String::from(&p.call_media), p.call_media_skip_quiet);
                p.save();
            })
            .release();
        self.as_mut()
            .on_hold_when_locked_changed(|p| {
                crate::notifications::set_hold_when_locked(p.hold_when_locked);
                p.save();
            })
            .release();
        self.as_mut()
            .on_notification_sound_changed(|p| {
                crate::platform::toast::set_sound(p.notification_sound);
                p.save();
            })
            .release();
        self.as_mut()
            .on_quiet_when_locked_changed(|p| {
                crate::notifications::set_quiet_when_locked(p.quiet_when_locked);
                p.save();
            })
            .release();
        self.as_mut()
            .on_enter_sends_changed(|p| {
                crate::settings::set_enter_sends(p.enter_sends);
                p.save();
            })
            .release();
        self.as_mut().on_right_click_long_press_changed(|p| p.save()).release();
        self.as_mut().on_hide_mirror_toolbar_changed(|p| p.save()).release();
        self.as_mut().on_mirror_toolbar_bottom_changed(|p| p.save()).release();
        self.as_mut().on_mirror_toolbar_left_changed(|p| p.save()).release();
        self.as_mut().on_mirror_toolbar_outside_changed(|p| p.save()).release();
        self.as_mut().on_mirror_toolbar_layout_changed(|p| p.save()).release();
        self.as_mut()
            .on_notification_media_changed(|p| {
                crate::media_interruptions::set_notification_media(&String::from(&p.notification_media));
                p.save();
            })
            .release();
        self.as_mut()
            .on_sync_dnd_changed(|p| {
                crate::notifications::set_sync_dnd(p.sync_dnd);
                p.save();
            })
            .release();
        self.as_mut()
            .on_send_to_menu_changed(|p| {
                crate::send_to::set_enabled(p.send_to_menu);
                p.save();
            })
            .release();
        self.as_mut()
            .on_auto_update_changed(|p| {
                crate::updater::set_auto(p.auto_update);
                set_machine_auto_in_background(p.auto_update && p.install_updates);
                p.save();
            })
            .release();
        self.as_mut()
            .on_daily_count_changed(|p| {
                crate::bridge::report::set_daily_count(p.daily_count);
                p.save();
            })
            .release();
        self.as_mut()
            .on_install_updates_changed(|p| {
                crate::updater::set_auto_install(p.install_updates);
                set_machine_auto_in_background(p.auto_update && p.install_updates);
                p.save();
            })
            .release();
        self.as_mut()
            .on_update_channel_changed(|p| {
                if let Some(channel) = crate::version::Channel::parse(&String::from(&p.update_channel)) {
                    crate::updater::set_channel(channel);
                    p.save();
                }
            })
            .release();
        self.as_mut()
            .on_battery_alerts_changed(|p| {
                crate::battery::set_enabled(p.battery_alerts);
                p.save();
            })
            .release();
        self.as_mut()
            .on_disconnect_alerts_changed(|p| {
                crate::disconnect_alerts::set_enabled(p.disconnect_alerts);
                p.save();
            })
            .release();
        self.as_mut()
            .on_battery_full_threshold_changed(|p| {
                let val = p.battery_full_threshold.clamp(50, 100) as u8;
                crate::settings::set_battery_full_threshold(val);
                p.save();
            })
            .release();
        self.as_mut()
            .on_phone_sound_buffer_ms_changed(|p| {
                crate::settings::set_phone_sound_buffer_ms(p.phone_sound_buffer_ms.clamp(20, 500) as u16);
                p.save();
            })
            .release();
        self.as_mut()
            .on_battery_low_threshold_changed(|p| {
                crate::settings::set_battery_low_threshold(p.battery_low_threshold.clamp(5, 50) as u8);
                p.save();
            })
            .release();
        self.as_mut().on_ui_scale_changed(|p| p.save()).release();
        self.as_mut().on_text_size_changed(|p| p.save()).release();
        self.as_mut()
            .on_phone_picture_changed(|p| {
                crate::phone_picture::set_mode(&crate::settings::normalize_phone_picture(&String::from(
                    &p.phone_picture,
                )));
                p.save();
            })
            .release();
        self.as_mut().on_font_family_changed(|p| p.save()).release();
        self.as_mut()
            .on_text_rendering_changed(|p| {
                crate::i18n::apply_text_rendering(
                    &String::from(&p.text_rendering),
                    &String::from(&p.ui_language),
                    &String::from(&p.theme),
                );
                p.save();
            })
            .release();
        self.as_mut()
            .on_start_with_windows_changed(|mut p| {
                let on = p.start_with_windows;
                p.as_mut().rust_mut().start_choice = Some(on);
                if p.start_put_back == Some(on) {
                    p.as_mut().rust_mut().start_put_back = None;
                } else {
                    // The sign-in entry is a registry or file write: off the
                    // GUI thread, in order with the other switches.
                    let qt = p.qt_thread();
                    crate::switch_worker::run(move || {
                        let Err(e) = crate::startup::apply(on) else { return };
                        tracing::warn!(error = %e, "can't change starting at sign-in");
                        let _ = qt.queue(move |mut p| {
                            // Changed again since: that change decides.
                            if p.start_with_windows != on {
                                return;
                            }
                            p.as_mut().rust_mut().start_put_back = Some(!on);
                            p.as_mut().set_start_with_windows(!on);
                            p.as_mut().switch_failed(
                                QString::from("startWithWindows"),
                                QString::from(&tr!(
                                    "Prefs",
                                    "Couldn't change this. Your system didn't allow it."
                                )),
                            );
                        });
                    });
                }
                p.save();
            })
            .release();
        self.as_mut()
            .on_recordings_format_changed(|p| {
                let fmt = RecordingFormat::from_str_lossy(&String::from(&p.recordings_format));
                crate::recordings::set_format(fmt);
                p.save();
            })
            .release();
        self.as_mut()
            .on_timeline_retention_days_changed(|p| {
                let days = p.timeline_retention_days.max(0) as u32;
                if let Some(node) = core_host::node() {
                    let _ = node.set_timeline_retention(nectarlink_core::TimelineRetention {
                        max_days: days,
                        max_entries: nectarlink_core::DEFAULT_TIMELINE_MAX_ENTRIES,
                    });
                }
                p.save();
            })
            .release();
        self.as_mut()
            .on_chat_retention_days_changed(|p| {
                if let Some(node) = core_host::node()
                    && let Err(e) = node.set_chat_retention_days(p.chat_retention_days.max(0) as u32)
                {
                    tracing::warn!(error = %e, "can't apply chat retention");
                }
                p.save();
            })
            .release();
        self.as_mut()
            .on_continuity_photo_hotkey_changed(|p| {
                crate::platform::tray::update_hotkeys(
                    &String::from(&p.continuity_photo_hotkey),
                    &String::from(&p.continuity_scan_hotkey),
                    &String::from(&p.command_palette_hotkey),
                    &String::from(&p.shelf_hotkey),
                );
                p.save();
            })
            .release();
        self.as_mut()
            .on_continuity_scan_hotkey_changed(|p| {
                crate::platform::tray::update_hotkeys(
                    &String::from(&p.continuity_photo_hotkey),
                    &String::from(&p.continuity_scan_hotkey),
                    &String::from(&p.command_palette_hotkey),
                    &String::from(&p.shelf_hotkey),
                );
                p.save();
            })
            .release();
        self.as_mut()
            .on_command_palette_hotkey_changed(|p| {
                crate::platform::tray::update_hotkeys(
                    &String::from(&p.continuity_photo_hotkey),
                    &String::from(&p.continuity_scan_hotkey),
                    &String::from(&p.command_palette_hotkey),
                    &String::from(&p.shelf_hotkey),
                );
                p.save();
            })
            .release();
        self.as_mut()
            .on_shelf_hotkey_changed(|p| {
                crate::platform::tray::update_hotkeys(
                    &String::from(&p.continuity_photo_hotkey),
                    &String::from(&p.continuity_scan_hotkey),
                    &String::from(&p.command_palette_hotkey),
                    &String::from(&p.shelf_hotkey),
                );
                p.save();
            })
            .release();
        self.as_mut()
            .on_agent_access_enabled_changed(|p| {
                let settings = p.current_settings();
                // Agents are held to it now; saving, and starting or stopping
                // the server, follow off the GUI thread.
                crate::agents::set_switches_now(&settings);
                save_in_background(settings);
            })
            .release();
        self.as_mut()
            .on_agent_read_only_changed(|p| {
                let settings = p.current_settings();
                crate::agents::set_switches_now(&settings);
                save_in_background(settings);
            })
            .release();
        self.as_mut()
            .on_local_api_enabled_changed(|mut p| {
                let token_path = crate::local_api::token_file_path();
                p.as_mut()
                    .set_local_api_token_path(QString::from(&token_path.to_string_lossy().into_owned()));
                let settings = p.current_settings();
                // Off, or private data off, holds now; saving, the token file
                // and starting the server follow off the GUI thread.
                crate::local_api::set_switches_now(&settings);
                save_in_background(settings);
            })
            .release();
        self.as_mut()
            .on_local_api_private_changed(|p| {
                let settings = p.current_settings();
                crate::local_api::set_switches_now(&settings);
                save_in_background(settings);
            })
            .release();
        self.as_mut()
            .on_local_api_port_changed(|mut p| {
                let token_path = crate::local_api::token_file_path();
                p.as_mut()
                    .set_local_api_token_path(QString::from(&token_path.to_string_lossy().into_owned()));
                save_in_background(p.current_settings());
            })
            .release();
        self.as_mut()
            .on_clipboard_auto_copy_received_files_changed(|p| {
                crate::settings::set_clipboard_auto_copy_received_files(p.clipboard_auto_copy_received_files);
                p.save();
            })
            .release();
        self.as_mut()
            .on_open_shared_files_changed(|p| {
                crate::settings::set_open_shared_files(p.open_shared_files);
                p.save();
            })
            .release();
        self.as_mut()
            .on_screen_edge_drop_changed(|p| {
                crate::settings::set_screen_edge_drop(
                    p.screen_edge_drop,
                    &String::from(&p.screen_edge_drop_side),
                );
                p.save();
            })
            .release();
        self.as_mut()
            .on_screen_edge_drop_side_changed(|p| {
                crate::settings::set_screen_edge_drop(
                    p.screen_edge_drop,
                    &String::from(&p.screen_edge_drop_side),
                );
                p.save();
            })
            .release();
        self.as_mut()
            .on_mirror_fps_changed(|p| {
                crate::settings::set_mirror_fps(u32::try_from(p.mirror_fps).unwrap_or(60));
                p.save();
            })
            .release();
        self.as_mut()
            .on_mirror_quality_changed(|p| {
                crate::settings::set_mirror_quality(&String::from(p.mirror_quality()));
                p.save();
            })
            .release();
        self.as_mut()
            .on_sync_passwords_changed(|p| {
                crate::settings::set_sync_passwords(p.sync_passwords);
                p.save();
            })
            .release();
        self.as_mut()
            .on_smaller_copied_photo_png_changed(|p| {
                crate::settings::set_smaller_copied_photo_png(p.smaller_copied_photo_png);
                p.save();
            })
            .release();
        self.as_mut()
            .on_notification_badge_all_changed(|p| {
                crate::settings::set_notification_badge_all(p.notification_badge_all);
                crate::badges::publish();
                p.save();
            })
            .release();
        self.as_mut()
            .on_keep_popups_paused_changed(|p| {
                crate::settings::set_keep_popups_paused(p.keep_popups_paused);
                p.save();
            })
            .release();
        // Saved for the next start: the core reads it once (#439).
        self.as_mut().on_usb_debugging_changed(|p| p.save()).release();
        self.as_mut().on_bluetooth_link_changed(|p| p.save()).release();
        self.as_mut()
            .on_notification_history_days_changed(|p| {
                crate::state::set_history_days(u32::try_from(p.notification_history_days).unwrap_or(1));
                // Shorter now: what's past it goes right away.
                let now = crate::state::unix_ms(std::time::SystemTime::now());
                crate::core_host::host().hub.update(|s| s.prune_history(now));
                p.save();
            })
            .release();
        self.as_mut()
            .on_sync_wifi_only_changed(|p| {
                crate::settings::set_sync_wifi_only(p.sync_wifi_only);
                p.save();
                crate::photo_backup::look_again();
            })
            .release();
        self.as_mut()
            .on_folder_sync_interval_secs_changed(|p| {
                let sane = crate::folder_sync::sane_interval_secs(
                    u32::try_from(p.folder_sync_interval_secs)
                        .unwrap_or(crate::folder_sync::DEFAULT_INTERVAL_SECS),
                );
                crate::settings::set_folder_sync_interval_secs(sane);
                p.save();
            })
            .release();
        self.as_mut()
            .on_flow_follow_clipboard_changed(|p| {
                crate::settings::set_flow_follow_clipboard(p.flow_follow_clipboard);
                p.save();
            })
            .release();
        self.as_mut()
            .on_nectar_island_changed(|p| {
                crate::settings::set_nectar_island(p.nectar_island);
                p.save();
            })
            .release();
        self.as_mut()
            .on_nectar_island_calls_changed(|p| {
                crate::settings::set_nectar_island_calls(p.nectar_island_calls);
                p.save();
            })
            .release();
        self.as_mut().on_nectar_island_transfers_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_media_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_notifications_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_edge_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_position_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_look_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_pc_media_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_step_aside_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_show_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_small_changed(|p| p.save()).release();
        self.as_mut().on_nectar_island_size_changed(|p| p.save()).release();
        self.as_mut()
            .on_menu_bar_status_changed(|p| {
                crate::settings::set_menu_bar_status(p.menu_bar_status);
                p.save();
            })
            .release();
        self.as_mut()
            .on_stream_pc_audio_to_phone_changed(|p| {
                crate::settings::set_stream_pc_audio_to_phone(p.stream_pc_audio_to_phone);
                p.save();
            })
            .release();
        self.as_mut()
            .on_share_pc_storage_changed(|p| {
                crate::settings::set_share_pc_storage(p.share_pc_storage);
                p.save();
            })
            .release();
        self.as_mut()
            .on_forward_pc_notifications_to_phone_changed(|p| {
                crate::settings::set_forward_pc_notifications_to_phone(p.forward_pc_notifications_to_phone);
                p.save();
            })
            .release();
        self.as_mut()
            .on_phone_beside_changed(|p| {
                crate::settings::set_phone_beside(
                    &p.phone_beside.to_string(),
                    &p.phone_beside_side.to_string(),
                );
                p.save();
            })
            .release();
        self.as_mut()
            .on_phone_beside_side_changed(|p| {
                crate::settings::set_phone_beside(
                    &p.phone_beside.to_string(),
                    &p.phone_beside_side.to_string(),
                );
                p.save();
            })
            .release();
        self.as_mut()
            .on_hide_cursor_on_phone_changed(|p| {
                crate::settings::set_hide_cursor_on_phone(p.hide_cursor_on_phone);
                p.save();
            })
            .release();
        self.as_mut()
            .on_away_mode_changed(|p| {
                crate::settings::set_away_mode(p.away_mode);
                p.save();
            })
            .release();
        self.as_mut().on_network_interface_changed(|p| p.save()).release();
        self.as_mut().on_walkthrough_completed_changed(|p| p.save()).release();
        self.as_mut()
            .on_walkthrough_step_changed(|mut p| {
                let clamped = p.walkthrough_step.clamp(0, 6);
                if p.walkthrough_step != clamped {
                    p.as_mut().set_walkthrough_step(clamped);
                    return;
                }
                p.save();
            })
            .release();
        self.as_mut().on_whats_new_dismissed_changed(|p| p.save()).release();
        self.as_mut().on_hive_invite_dismissed_changed(|p| p.save()).release();
        self.as_mut().on_star_prompt_done_changed(|p| p.save()).release();
        self.as_mut().on_star_prompt_minutes_changed(|p| p.save()).release();
        self.as_mut().on_community_prompt_done_changed(|p| p.save()).release();
        self.as_mut().on_community_prompt_due_changed(|p| p.save()).release();
        self.as_mut().on_community_prompt_count_changed(|p| p.save()).release();
        self.as_mut()
            .on_hide_from_screen_capture_changed(|p| {
                crate::bridge::native::ffi::set_hide_from_screen_capture(p.hide_from_screen_capture);
                p.save();
            })
            .release();
        self.as_mut()
            .on_clear_photo_thumbnails_on_disconnect_changed(|p| {
                crate::settings::set_clear_photo_thumbnails_on_disconnect(
                    p.clear_photo_thumbnails_on_disconnect,
                );
                if p.clear_photo_thumbnails_on_disconnect {
                    crate::photos::clear_offline_devices_cache();
                }
                p.save();
            })
            .release();

        super::subscribe(self.qt_thread(), crate::state::Changes::PREFS, Self::refresh_runtime_flags);
        // Asking Windows takes a moment: not on this thread.
        let qt = self.qt_thread();
        nectarlink_core::threads::spawn("update-channel-shared", move || {
            let shared = crate::updater::task_installs();
            let _ = qt.queue(move |p| p.set_update_channel_shared(shared));
        });
    }
}

impl qobject::Preferences {
    fn refresh_runtime_flags(mut self: Pin<&mut Self>) {
        // The folder for received files may have gone away or come back.
        self.as_mut().show_received_folder();
        let on = crate::pc_audio_stream::is_enabled();
        if *self.stream_pc_audio_to_phone() != on {
            self.as_mut().set_stream_pc_audio_to_phone(on);
        }
        let disk = Settings::load(&core_host::host().data_dir);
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
        if *self.rail_devices() != rail {
            self.as_mut().set_rail_devices(rail);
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
        let settings = self.current_settings();
        let _ = settings.save(&core_host::host().data_dir);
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

    pub fn preview_beside_zone(self: Pin<&mut Self>) {
        self.beside_zone_preview_requested();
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
            if password.is_empty() { None } else { crate::settings::protect_obs_password(&password) }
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
        let Some(path) = picked_folder(url, "recordings") else {
            return;
        };
        self.as_mut().rust_mut().custom_recordings_folder = Some(path.clone());
        self.as_mut().set_recordings_folder(QString::from(&path.to_string_lossy().into_owned()));
        self.as_mut().set_recordings_folder_is_default(false);
        crate::recordings::set_folder(Some(path));
        self.save();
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

    pub fn reset_recordings_folder(mut self: Pin<&mut Self>) {
        let default = crate::recordings::default_folder();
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
        // The same pair twice would sync it twice.
        if rules
            .iter()
            .any(|r| r.phone_id == phone_id && r.phone_folder == phone_trimmed && r.pc_folder == pc_trimmed)
        {
            return;
        }
        let next_id = new_rule_id("sync", rules.iter().map(|r| r.id.as_str()));
        // Anything unknown gets the mode that can't change the phone.
        let mode = match String::from(mode) {
            m if m == crate::folder_sync::MODE_PC_TO_PHONE || m == crate::folder_sync::MODE_TWO_WAY => m,
            _ => crate::folder_sync::MODE_PHONE_TO_PC.to_owned(),
        };
        let patterns = crate::folder_sync::parse_ignore_patterns(&String::from(ignore_patterns));
        rules.push(crate::folder_sync::FolderSyncRule {
            id: next_id,
            phone_id,
            phone_folder: phone_trimmed,
            pc_folder: pc_trimmed.to_owned(),
            remove_deleted: remove_deleted && mode != crate::folder_sync::MODE_PC_TO_PHONE,
            mode,
            enabled: true,
            ignore_patterns: patterns,
            include_dotfiles,
        });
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

    pub fn suggested_sync_folder(&self, phone_folder: &QString) -> QString {
        let path = crate::folder_sync::suggested_pc_folder(&String::from(phone_folder));
        QString::from(&path.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default())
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
        let mode = match String::from(mode) {
            m if m == crate::folder_sync::MODE_PC_TO_PHONE || m == crate::folder_sync::MODE_TWO_WAY => m,
            _ => crate::folder_sync::MODE_PHONE_TO_PC.to_owned(),
        };
        let patterns = crate::folder_sync::parse_ignore_patterns(&String::from(ignore_patterns));
        let mut rules = crate::settings::folder_sync_rules();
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

    pub fn pc_folder_keeping_name(&self, base: &QString, phone_folder: &QString) -> QString {
        let base = folder_from_url(base)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| String::from(base));
        QString::from(
            &crate::folder_sync::pc_folder_keeping_name(&base, &String::from(phone_folder))
                .unwrap_or_default(),
        )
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
        if let Some(rule) = rules.iter_mut().find(|r| r.id == id) {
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
        let mut rules = crate::settings::automation_rules();
        let next_id = new_rule_id("auto", rules.iter().map(|r| r.id.as_str()));
        rules.push(crate::automations::AutomationRule {
            id: next_id,
            name: format!("{trig} → {act}"),
            enabled: true,
            trigger: trig,
            action_kind: act,
            action_arg: String::from(param).trim().to_owned(),
        });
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
            close_to_tray: p.close_to_tray,
            close_choice_made: p.close_choice_made,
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
            mute_while_watched: p.mute_while_watched,
            pc_screen_resolution: crate::settings::sane_pc_screen_resolution(p.pc_screen_resolution),
            pc_screen_fps: crate::settings::sane_pc_screen_fps(p.pc_screen_fps),
            own_name: String::from(&p.own_name).trim().to_owned(),
            language: String::from(&p.language),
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
            enter_sends: p.enter_sends,
            right_click_long_press: p.right_click_long_press,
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
            battery_full_threshold: p.battery_full_threshold.clamp(50, 100) as u8,
            battery_low_threshold: p.battery_low_threshold.clamp(5, 50) as u8,
            phone_sound_buffer_ms: p.phone_sound_buffer_ms.clamp(20, 500) as u16,
            phone_sound_volume: crate::settings::phone_sound_volume(),
            ui_scale: u16::try_from(p.ui_scale).unwrap_or(100),
            text_size: u16::try_from(p.text_size).unwrap_or(100),
            font_family: crate::settings::normalize_font_family(&String::from(&p.font_family)),
            text_rendering: crate::settings::normalize_text_rendering(&String::from(&p.text_rendering)),
            phone_picture: crate::settings::normalize_phone_picture(&String::from(&p.phone_picture)),
            keep_screen_off: crate::settings::keep_screen_off_phones(),
            device_nicknames: crate::settings::device_nicknames(),
            pinned_apps: crate::settings::pinned_apps_all(),
            home_layouts: crate::settings::home_layouts_all(),
            rail_devices: crate::settings::rail_devices(),
            rail_pages: crate::settings::rail_pages(),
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
            webcam_camera: crate::webcam::camera().to_owned(),
            webcam_source: crate::webcam::source().as_str().to_owned(),
            webcam_file: crate::webcam::video_file(),
            phone_mic_output: crate::phone_mic::chosen_output(),
            phone_mic_gain: crate::phone_mic::gain(),
            call_mic: crate::call_audio::chosen_mic(),
            timeline_retention_days: p.timeline_retention_days.max(0) as u32,
            chat_retention_days: p.chat_retention_days.max(0) as u32,
            continuity_photo_hotkey: String::from(&p.continuity_photo_hotkey),
            continuity_scan_hotkey: String::from(&p.continuity_scan_hotkey),
            command_palette_hotkey: String::from(&p.command_palette_hotkey),
            shelf_hotkey: String::from(&p.shelf_hotkey),
            type_otp_hotkey_on: p.type_otp_hotkey_on,
            type_otp_hotkey: String::from(&p.type_otp_hotkey).trim().to_owned(),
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
            stream_pc_audio_to_phone: p.stream_pc_audio_to_phone,
            pc_audio_phones: crate::settings::pc_audio_phones(),
            share_pc_storage: p.share_pc_storage,
            forward_pc_notifications_to_phone: p.forward_pc_notifications_to_phone,
            phone_beside: p.phone_beside.to_string(),
            phone_beside_side: p.phone_beside_side.to_string(),
            hide_cursor_on_phone: p.hide_cursor_on_phone,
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
        }
    }

    fn save(self: Pin<&mut Self>) {
        save_in_background(self.current_settings());
    }
}

/// The pinned sidebar devices as QML reads them: a JSON list of IDs.
fn rail_devices_json(devices: &[String]) -> QString {
    QString::from(&serde_json::to_string(devices).unwrap_or_else(|_| "[]".into()))
}

/// The sidebar's movable pages as QML reads them: always all movable page keys
/// in the effective order.
fn rail_pages_json(pages: &[String]) -> QString {
    let full = crate::settings::effective_rail_pages(pages);
    QString::from(&serde_json::to_string(&full).unwrap_or_else(|_| "[]".into()))
}

/// The excluded clipboard apps as QML reads them:
/// `[{ exe, name, icon, mode }]`, sorted by display name so switching an app's
/// mode never jumps its row.
fn clipboard_excluded_apps_json(excluded: &[String], history_only: &[String], lookup_icons: bool) -> QString {
    QString::from(&clipboard_entries_json(excluded, history_only, lookup_icons))
}

fn clipboard_entries_json(excluded: &[String], history_only: &[String], lookup_icons: bool) -> String {
    let tagged: Vec<(String, &str)> = excluded
        .iter()
        .map(|exe| (exe.clone(), crate::settings::ClipboardAppExclusion::Excluded.as_str()))
        .chain(
            history_only
                .iter()
                .map(|exe| (exe.clone(), crate::settings::ClipboardAppExclusion::HistoryOnly.as_str())),
        )
        .collect();
    #[cfg(windows)]
    let mut entries = crate::platform::clipboard::describe_excluded_apps(&tagged, lookup_icons);
    #[cfg(not(windows))]
    let mut entries: Vec<crate::clipboard::ExcludedAppEntry> = {
        let _ = lookup_icons;
        tagged
            .into_iter()
            .map(|(exe, mode)| crate::clipboard::ExcludedAppEntry {
                name: crate::clipboard::display_name_from_exe(&exe),
                exe,
                icon: String::new(),
                mode: mode.to_owned(),
            })
            .collect()
    };
    entries.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.exe.to_ascii_lowercase().cmp(&b.exe.to_ascii_lowercase()))
    });
    serde_json::to_string(&entries).unwrap_or_else(|_| "[]".into())
}

/// The pinned sidebar devices that are still paired, so a place counted in
/// the sidebar (which shows only those) is a place in the list.
fn paired_rail_devices() -> Vec<String> {
    let paired: Vec<String> =
        core_host::host().hub.read(|s| s.devices.iter().map(|d| d.id.to_string()).collect());
    crate::settings::rail_devices_among(crate::settings::rail_devices(), &paired)
}

/// Tells the update task whether updates install by themselves: files under
/// a shared folder, so off the GUI thread, in order with the other switches.
/// A failure only means the task keeps its last answer (it's logged); the
/// switch itself has taken effect in the app.
fn set_machine_auto_in_background(on: bool) {
    crate::switch_worker::run(move || crate::updater::set_machine_auto(on, true));
}

/// Saves off the UI thread (the write is flushed to disk, which can take a
/// moment), newest settings last even when changes come in quick succession.
fn save_in_background(settings: Settings) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    static WRITTEN: Mutex<u64> = Mutex::new(0);
    let seq = NEXT.fetch_add(1, Ordering::SeqCst) + 1;
    let save = move |settings: Settings| {
        let mut written = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
        if *written > seq {
            return; // A newer save already ran.
        }
        if let Err(e) = settings.save(&core_host::host().data_dir) {
            tracing::warn!(error = %e, "can't save preferences");
        } else {
            crate::local_api::sync_from_settings();
            crate::agents::sync_from_settings();
        }
        *written = seq;
    };
    let fallback = settings.clone();
    if let Err(e) = std::thread::Builder::new().name("save-preferences".into()).spawn(move || save(settings))
    {
        // Better a moment on the UI thread than a change that's lost.
        tracing::warn!(error = %e, "can't save preferences in the background");
        save(fallback);
    }
}

/// An ID for a new folder sync or automation rule that no existing rule
/// has. Counting rules gave a new rule a deleted one's number while another
/// rule still had it, so removing either removed both.
fn new_rule_id<'a>(prefix: &str, taken: impl Iterator<Item = &'a str>) -> String {
    let taken: std::collections::HashSet<&str> = taken.collect();
    let mut n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    loop {
        let id = format!("{prefix}-{n}");
        if !taken.contains(id.as_str()) {
            return id;
        }
        n = n.wrapping_add(1);
    }
}

/// The folder a picker's `file:` URL (or a plain path) names, with this
/// system's separators: Qt gives `C:/x`, and a network share keeps its `//`.
fn folder_from_url(url: &QString) -> Option<PathBuf> {
    let raw = match QUrl::from(url).to_local_file().map(|p| String::from(&p)).filter(|s| !s.is_empty()) {
        Some(local) => local,
        // Not a `file:` URL: a plain path, or a place with no folder on disk
        // behind it (Windows' Home or Gallery), which isn't one.
        None => Some(String::from(url)).filter(|text| names_a_path(text))?,
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    #[cfg(windows)]
    let trimmed = trimmed.replace('/', "\\");
    Some(PathBuf::from(trimmed))
}

/// Whether `text` reads as a path rather than a URL: nothing before a colon
/// that could be a URL's scheme, or a single letter, a Windows drive
/// (`D:/Phone`).
fn names_a_path(text: &str) -> bool {
    let Some((scheme, _)) = text.trim().split_once(':') else {
        return true;
    };
    let is_scheme = scheme.len() > 1
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    !is_scheme
}

/// The folder a folder picker chose for `what` ("recordings", "received
/// files"), when files can be saved in it. Otherwise the user hears why
/// (#1102): a choice that just doesn't stick looks like a picker that's broken.
fn local_folder(url: &QString, what: &str) -> Option<PathBuf> {
    let Some(path) = folder_from_url(url) else {
        tracing::warn!(what, "the folder picker gave no folder on this PC");
        crate::bridge::app::show_message(tr!(
            "Prefs",
            "That isn't a folder on this PC. Choose a folder on one of its drives."
        ));
        return None;
    };
    Some(path)
}

fn folder_unwritable(what: &str) {
    tracing::warn!(what, "the folder picked can't take files");
    crate::bridge::app::show_message(tr!(
        "Prefs",
        "Files can't be saved in that folder. Choose another one."
    ));
}

fn picked_folder(url: &QString, what: &str) -> Option<PathBuf> {
    let path = local_folder(url, what)?;
    if !crate::settings::folder_is_writable(&path) {
        folder_unwritable(what);
        return None;
    }
    tracing::info!(what, "a new folder was picked");
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::new_rule_id;

    #[test]
    fn only_paths_count_as_folders_without_a_file_url() {
        use super::names_a_path;
        assert!(names_a_path(r"D:\Phone"));
        assert!(names_a_path("D:/plain"));
        assert!(names_a_path(r"\\server\share"));
        assert!(names_a_path("/home/me/Music"));
        assert!(names_a_path("Relative folder"));
        assert!(names_a_path("/home/me/a:b"), "a colon further on");
        // Places the Windows picker can show that aren't folders on disk.
        assert!(!names_a_path("shell:::{F874310E-B6B7-47DC-BC84-B9E6B38F5903}"));
        assert!(!names_a_path("clsid:{20D04FE0-3AEA-1069-A2D8-08002B30309D}"));
        assert!(!names_a_path("file:"));
        assert!(!names_a_path("https://example.com/folder"));
    }

    #[cfg(windows)]
    #[test]
    fn a_chosen_folder_reads_as_a_windows_path() {
        use super::folder_from_url;
        use cxx_qt_lib::QString;
        let path = |url: &str| folder_from_url(&QString::from(url)).map(|p| p.to_string_lossy().into_owned());
        assert_eq!(path("file:///C:/Users/me/Phone%20sync").as_deref(), Some(r"C:\Users\me\Phone sync"));
        assert_eq!(path("file://server/share/photos").as_deref(), Some(r"\\server\share\photos"));
        assert_eq!(path("D:/plain").as_deref(), Some(r"D:\plain"));
        assert_eq!(path("  "), None);
    }

    #[test]
    fn a_new_rule_never_gets_an_id_in_use() {
        // The old scheme: rules 1 and 2, rule 1 deleted, the next one became 2 again.
        let first = new_rule_id("sync", ["sync-2"].into_iter());
        assert!(first.starts_with("sync-") && first != "sync-2");
        let second = new_rule_id("sync", ["sync-2", first.as_str()].into_iter());
        assert_ne!(second, first);
        assert!(new_rule_id("auto", std::iter::empty()).starts_with("auto-"));
    }
}
