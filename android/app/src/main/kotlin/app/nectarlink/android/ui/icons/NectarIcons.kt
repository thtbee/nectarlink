// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.icons

import androidx.annotation.DrawableRes
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R

/**
 * Shared icon size ramp (docs/design/tokens.json, icons plan §4.2–§4.3).
 * Floor for interactive and readable icons is [Xs] (16 dp); [TwoXs] (12 dp) is decorative only.
 */
object NectarIconSize {
    val TwoXs = 12.dp
    val Xs = 16.dp
    val Sm = 18.dp
    val Md = 20.dp
    val Lg = 24.dp
    val Xl = 32.dp
    val TwoXl = 40.dp
}

/** Bottom dock destinations with outlined/filled pairs. */
enum class NavTabIcon {
    Home,
    Settings,
}

/** Metadata for one Material Symbols Rounded vector drawable in the Android set. */
data class NectarIconSpec(
    @DrawableRes val resId: Int,
    val drawableName: String,
    val materialName: String,
    val opsz: Int = 20,
    val weight: Int = 400,
    val filled: Boolean = false,
    val autoMirrored: Boolean = false,
)

/**
 * Single entry point for Android UI icons (Material Symbols Rounded, Apache-2.0).
 *
 * Keeps the same metaphors as the desktop app (send = paper plane, deck = dashboard,
 * settings = Material gear, USB = Material USB). Selected and "on" states switch to the
 * filled glyph instead of scaling; media transport glyphs stay filled on both apps.
 *
 * Settings-surface icons ([MoreVertical], [CheckLight]) stay at wght 300 so they stay
 * light alongside Settings copy rather than heavy.
 */
object NectarIcons {

    // ---- Navigation & App Bar (opsz 24) ----
    @DrawableRes val Back: Int = R.drawable.ic_back
    @DrawableRes val QrScanner: Int = R.drawable.ic_qr
    @DrawableRes val Refresh: Int = R.drawable.ic_refresh
    @DrawableRes val WhatsNew: Int = R.drawable.ic_whats_new
    @DrawableRes val Gamepad: Int = R.drawable.ic_gamepad
    @DrawableRes val MoreVertical: Int = R.drawable.ic_more_vertical
    @DrawableRes val Add: Int = R.drawable.ic_add
    @DrawableRes val Share: Int = R.drawable.ic_share
    @DrawableRes val File: Int = R.drawable.ic_description
    @DrawableRes val Music: Int = R.drawable.ic_music
    @DrawableRes val PriorityHigh: Int = R.drawable.ic_priority_high

    // ---- Dock Navigation Pairs (opsz 20, outlined + filled) ----
    @DrawableRes val Home: Int = R.drawable.ic_home
    @DrawableRes val HomeFilled: Int = R.drawable.ic_home_filled
    @DrawableRes val Settings: Int = R.drawable.ic_settings
    @DrawableRes val SettingsFilled: Int = R.drawable.ic_settings_filled

    // ---- Media Transport (opsz 24, filled, never mirrored) ----
    @DrawableRes val Play: Int = R.drawable.ic_play
    @DrawableRes val Pause: Int = R.drawable.ic_pause
    @DrawableRes val SkipNext: Int = R.drawable.ic_skip_next
    @DrawableRes val SkipPrevious: Int = R.drawable.ic_skip_previous
    @DrawableRes val FastForward: Int = R.drawable.ic_fast_forward
    @DrawableRes val FastRewind: Int = R.drawable.ic_fast_rewind

    // ---- Quick Settings Tiles (opsz 24, white) & USB ----
    @DrawableRes val QsClipboard: Int = R.drawable.ic_qs_clipboard
    @DrawableRes val QsUsb: Int = R.drawable.ic_qs_usb
    @DrawableRes val Usb: Int = R.drawable.ic_usb

    // ---- Home, Chat, Audio, Queue & Common UI (opsz 20) ----
    @DrawableRes val Chat: Int = R.drawable.ic_chat
    @DrawableRes val Clipboard: Int = R.drawable.ic_clipboard
    @DrawableRes val Close: Int = R.drawable.ic_close
    @DrawableRes val OpenExternal: Int = R.drawable.ic_open_external
    @DrawableRes val Send: Int = R.drawable.ic_send
    @DrawableRes val Desktop: Int = R.drawable.ic_desktop
    @DrawableRes val Dashboard: Int = R.drawable.ic_dashboard
    @DrawableRes val Schedule: Int = R.drawable.ic_schedule
    @DrawableRes val Videocam: Int = R.drawable.ic_videocam
    @DrawableRes val Folder: Int = R.drawable.ic_folder
    @DrawableRes val FolderOpen: Int = R.drawable.ic_folder_open
    @DrawableRes val Mic: Int = R.drawable.ic_mic
    @DrawableRes val MicFilled: Int = R.drawable.ic_mic_filled
    @DrawableRes val MicOff: Int = R.drawable.ic_mic_off
    @DrawableRes val MicOffFilled: Int = R.drawable.ic_mic_off_filled
    @DrawableRes val Notifications: Int = R.drawable.ic_notifications
    @DrawableRes val NotificationsActive: Int = R.drawable.ic_notifications_active
    @DrawableRes val Speaker: Int = R.drawable.ic_speaker
    @DrawableRes val SpeakerFilled: Int = R.drawable.ic_speaker_filled
    @DrawableRes val VolumeDown: Int = R.drawable.ic_volume_down
    @DrawableRes val SoundOff: Int = R.drawable.ic_sound_off
    @DrawableRes val SoundOffFilled: Int = R.drawable.ic_sound_off_filled
    @DrawableRes val Link: Int = R.drawable.ic_link
    @DrawableRes val ExpandMore: Int = R.drawable.ic_expand_more
    @DrawableRes val ChevronRight: Int = R.drawable.ic_chevron_right
    @DrawableRes val Check: Int = R.drawable.ic_check
    @DrawableRes val CheckLight: Int = R.drawable.ic_check_light

    // ---- Deck & Remote/Mirror Screen (opsz 20) ----
    @DrawableRes val Lock: Int = R.drawable.ic_lock
    @DrawableRes val Window: Int = R.drawable.ic_web_asset
    @DrawableRes val Camera: Int = R.drawable.ic_photo_camera
    @DrawableRes val Keyboard: Int = R.drawable.ic_keyboard
    @DrawableRes val KeyboardFilled: Int = R.drawable.ic_keyboard_filled
    @DrawableRes val Language: Int = R.drawable.ic_language
    @DrawableRes val TextFields: Int = R.drawable.ic_text_fields
    @DrawableRes val Apps: Int = R.drawable.ic_apps
    @DrawableRes val Terminal: Int = R.drawable.ic_terminal
    @DrawableRes val ToggleOff: Int = R.drawable.ic_toggle_off
    @DrawableRes val ToggleOn: Int = R.drawable.ic_toggle_on
    @DrawableRes val Bolt: Int = R.drawable.ic_bolt
    @DrawableRes val BatteryFull: Int = R.drawable.ic_battery_full
    @DrawableRes val Star: Int = R.drawable.ic_star
    @DrawableRes val Power: Int = R.drawable.ic_power
    @DrawableRes val ZoomIn: Int = R.drawable.ic_zoom_in
    @DrawableRes val ZoomOut: Int = R.drawable.ic_zoom_out
    @DrawableRes val MagnifierOff: Int = R.drawable.ic_search_off
    @DrawableRes val TouchApp: Int = R.drawable.ic_touch_app
    @DrawableRes val MouseCursor: Int = R.drawable.ic_mouse_cursor
    @DrawableRes val MouseCursorFilled: Int = R.drawable.ic_mouse_cursor_filled
    @DrawableRes val LeftClick: Int = R.drawable.ic_left_click
    @DrawableRes val RightClick: Int = R.drawable.ic_right_click
    @DrawableRes val Copy: Int = R.drawable.ic_copy
    @DrawableRes val TaskView: Int = R.drawable.ic_task_view
    @DrawableRes val Undo: Int = R.drawable.ic_undo
    @DrawableRes val KeyboardReturn: Int = R.drawable.ic_keyboard_return
    @DrawableRes val Backspace: Int = R.drawable.ic_backspace
    @DrawableRes val Fullscreen: Int = R.drawable.ic_fullscreen
    @DrawableRes val FullscreenExit: Int = R.drawable.ic_fullscreen_exit
    @DrawableRes val ArrowLeft: Int = R.drawable.ic_arrow_left
    @DrawableRes val ArrowUp: Int = R.drawable.ic_arrow_up
    @DrawableRes val ArrowDown: Int = R.drawable.ic_arrow_down
    @DrawableRes val ArrowRight: Int = R.drawable.ic_arrow_right

    // ---- Home cards & Edit Home (opsz 20) ----
    @DrawableRes val Edit: Int = R.drawable.ic_edit
    @DrawableRes val Redo: Int = R.drawable.ic_redo
    @DrawableRes val DragIndicator: Int = R.drawable.ic_drag_indicator
    @DrawableRes val VisibilityOff: Int = R.drawable.ic_visibility_off
    @DrawableRes val Tune: Int = R.drawable.ic_tune
    @DrawableRes val LockOpen: Int = R.drawable.ic_lock_open
    @DrawableRes val DarkMode: Int = R.drawable.ic_dark_mode
    @DrawableRes val Restart: Int = R.drawable.ic_restart
    @DrawableRes val History: Int = R.drawable.ic_history
    @DrawableRes val Wifi: Int = R.drawable.ic_wifi

    // ---- Widgets (opsz 20, unified with in-app glyphs) ----
    @DrawableRes val WidgetBell: Int = R.drawable.ic_widget_bell
    @DrawableRes val WidgetChevron: Int = R.drawable.ic_widget_chevron
    @DrawableRes val WidgetClip: Int = R.drawable.ic_widget_clip
    @DrawableRes val WidgetFile: Int = R.drawable.ic_widget_file
    @DrawableRes val WidgetPc: Int = R.drawable.ic_widget_pc
    @DrawableRes val WidgetPower: Int = R.drawable.ic_widget_power
    @DrawableRes val WidgetSend: Int = R.drawable.ic_widget_send

    /**
     * Settings' own glyphs (Material Symbols Rounded, opsz 24, wght 300): light beside its
     * copy, for the section list, devices and the few rows that lead with an icon.
     */
    object Pref {
        @DrawableRes val Power: Int = R.drawable.ic_settings_power
        @DrawableRes val Notifications: Int = R.drawable.ic_settings_notifications
        @DrawableRes val Calls: Int = R.drawable.ic_settings_calls
        @DrawableRes val Clipboard: Int = R.drawable.ic_settings_clipboard
        @DrawableRes val Files: Int = R.drawable.ic_settings_files
        @DrawableRes val Screen: Int = R.drawable.ic_settings_screen
        @DrawableRes val Sound: Int = R.drawable.ic_settings_sound
        @DrawableRes val Connection: Int = R.drawable.ic_settings_connection
        @DrawableRes val Battery: Int = R.drawable.ic_settings_battery
        @DrawableRes val Appearance: Int = R.drawable.ic_settings_appearance
        @DrawableRes val Privacy: Int = R.drawable.ic_settings_privacy
        @DrawableRes val Help: Int = R.drawable.ic_settings_help
        @DrawableRes val Pc: Int = R.drawable.ic_settings_pc
        @DrawableRes val Phone: Int = R.drawable.ic_settings_phone
        @DrawableRes val Add: Int = R.drawable.ic_settings_add
        @DrawableRes val Name: Int = R.drawable.ic_settings_name
        @DrawableRes val Search: Int = R.drawable.ic_settings_search
        @DrawableRes val Chevron: Int = R.drawable.ic_settings_chevron
        @DrawableRes val Warning: Int = R.drawable.ic_settings_warning
        @DrawableRes val CheckCircle: Int = R.drawable.ic_settings_check_circle
        @DrawableRes val Report: Int = R.drawable.ic_settings_report
        @DrawableRes val Reports: Int = R.drawable.ic_settings_reports
        @DrawableRes val Guide: Int = R.drawable.ic_settings_guide
        @DrawableRes val Walkthrough: Int = R.drawable.ic_settings_walkthrough
        @DrawableRes val Language: Int = R.drawable.ic_settings_language
        @DrawableRes val Apps: Int = R.drawable.ic_settings_apps
        @DrawableRes val Mic: Int = R.drawable.ic_settings_mic
        @DrawableRes val Camera: Int = R.drawable.ic_settings_camera
        @DrawableRes val Link: Int = R.drawable.ic_settings_link
        @DrawableRes val Fingerprint: Int = R.drawable.ic_settings_fingerprint
        @DrawableRes val Away: Int = R.drawable.ic_settings_away
        @DrawableRes val Open: Int = R.drawable.ic_settings_open
        @DrawableRes val Info: Int = R.drawable.ic_settings_info
        @DrawableRes val Expand: Int = R.drawable.ic_settings_expand
        @DrawableRes val Close: Int = R.drawable.ic_settings_close
        @DrawableRes val Back: Int = R.drawable.ic_settings_back
    }

    /** Selected dock tab takes the filled glyph; unselected keeps full size and outlined glyph. */
    @DrawableRes
    fun forTab(tab: NavTabIcon, selected: Boolean): Int = when (tab) {
        NavTabIcon.Home -> if (selected) HomeFilled else Home
        NavTabIcon.Settings -> if (selected) SettingsFilled else Settings
    }

    /** Transport playback toggle: always filled on both apps. */
    @DrawableRes
    fun forPlayback(playing: Boolean): Int = if (playing) Pause else Play

    /** Speaker/mute toggle: switches glyph AND fills when muted so state never rests on colour alone. */
    @DrawableRes
    fun forMute(muted: Boolean, filledWhenMuted: Boolean = true): Int = when {
        muted && filledWhenMuted -> SoundOffFilled
        muted -> SoundOff
        else -> Speaker
    }

    /** Active audio output / phone speaker row toggle. */
    @DrawableRes
    fun forSpeakerActive(active: Boolean): Int = if (active) SpeakerFilled else Speaker

    /** Microphone toggle: switches glyph when muted and fills when active or muted-on. */
    @DrawableRes
    fun forMic(muted: Boolean = false, active: Boolean = false): Int = when {
        muted -> if (active) MicOffFilled else MicOff
        active -> MicFilled
        else -> Mic
    }

    /** Ring PC toggle: active filled ringing bell while ringing, outlined bell at rest. */
    @DrawableRes
    fun forRing(ringing: Boolean): Int = if (ringing) NotificationsActive else Notifications

    /** PC screen viewer Touch / Mouse mode button. */
    @DrawableRes
    fun forMirrorMode(mouseMode: Boolean): Int = if (mouseMode) MouseCursorFilled else TouchApp

    /** PC screen viewer keyboard toggle. */
    @DrawableRes
    fun forKeyboard(open: Boolean): Int = if (open) KeyboardFilled else Keyboard

    /** PC screen viewer expand / collapse toggle. */
    @DrawableRes
    fun forFullScreen(isFullScreen: Boolean): Int = if (isFullScreen) FullscreenExit else Fullscreen

    /**
     * Maps a Deck tile icon key to the unified Material Symbols Rounded drawable,
     * matching desktop DeckPage.qml metaphors and using filled glyphs for transport and
     * highlighted toggle states.
     */
    @DrawableRes
    fun forDeckIcon(name: String, highlighted: Boolean = false): Int = when (name) {
        "play", "play_pause" -> Play
        "pause" -> Pause
        "skip_next", "next" -> SkipNext
        "skip_previous", "prev" -> SkipPrevious
        "volume_up" -> Speaker
        "volume_down" -> VolumeDown
        "volume_off", "volume_mute" -> if (highlighted) SoundOffFilled else SoundOff
        "mic" -> if (highlighted) MicFilled else Mic
        "mic_off" -> if (highlighted) MicOffFilled else MicOff
        "lock" -> Lock
        "desktop" -> Desktop
        "switch_window", "window", "windows" -> Window
        "screenshot", "camera" -> Camera
        "shortcut", "keyboard" -> Keyboard
        "globe" -> Language
        "text" -> TextFields
        "app", "rocket" -> Apps
        "terminal" -> Terminal
        "restart" -> Refresh
        "toggle" -> ToggleOff
        "toggle_on" -> ToggleOn
        "spark", "sparkle", "bolt" -> Bolt
        "music" -> Music
        "video" -> Videocam
        "folder" -> Folder
        "star" -> Star
        "bell" -> Notifications
        "power" -> Power
        "zoom_in" -> ZoomIn
        "zoom_out" -> ZoomOut
        "magnifier_off" -> MagnifierOff
        else -> Power
    }

    /** Every Material Symbols Rounded drawable shipped on Android, with mirroring & weight metadata. */
    val allSpecs: List<NectarIconSpec> = listOf(
        NectarIconSpec(Back, "ic_back", "arrow_back", opsz = 24, autoMirrored = true),
        NectarIconSpec(QrScanner, "ic_qr", "qr_code_scanner", opsz = 24),
        NectarIconSpec(Refresh, "ic_refresh", "refresh", opsz = 24),
        // The app's own rounder megaphone, as on the PC, not Material's campaign (#1273).
        NectarIconSpec(WhatsNew, "ic_whats_new", "campaign", opsz = 24, autoMirrored = true),
        NectarIconSpec(Gamepad, "ic_gamepad", "sports_esports", opsz = 24),
        NectarIconSpec(MoreVertical, "ic_more_vertical", "more_vert", opsz = 24, weight = 300),
        NectarIconSpec(Add, "ic_add", "add", opsz = 24),
        NectarIconSpec(Share, "ic_share", "share", opsz = 24),
        NectarIconSpec(File, "ic_description", "description", opsz = 24),
        NectarIconSpec(Music, "ic_music", "music_note", opsz = 24),
        NectarIconSpec(PriorityHigh, "ic_priority_high", "priority_high", opsz = 24),
        NectarIconSpec(Home, "ic_home", "home"),
        NectarIconSpec(HomeFilled, "ic_home_filled", "home", filled = true),
        NectarIconSpec(Settings, "ic_settings", "settings"),
        NectarIconSpec(SettingsFilled, "ic_settings_filled", "settings", filled = true),
        NectarIconSpec(Play, "ic_play", "play_arrow", opsz = 24, filled = true),
        NectarIconSpec(Pause, "ic_pause", "pause", opsz = 24, filled = true),
        NectarIconSpec(SkipNext, "ic_skip_next", "skip_next", opsz = 24, filled = true),
        NectarIconSpec(SkipPrevious, "ic_skip_previous", "skip_previous", opsz = 24, filled = true),
        NectarIconSpec(FastForward, "ic_fast_forward", "fast_forward", opsz = 24, filled = true),
        NectarIconSpec(FastRewind, "ic_fast_rewind", "fast_rewind", opsz = 24, filled = true),
        NectarIconSpec(QsClipboard, "ic_qs_clipboard", "content_paste", opsz = 24),
        NectarIconSpec(QsUsb, "ic_qs_usb", "usb", opsz = 24),
        NectarIconSpec(Usb, "ic_usb", "usb", opsz = 24),
        NectarIconSpec(Chat, "ic_chat", "chat", autoMirrored = true),
        NectarIconSpec(Clipboard, "ic_clipboard", "content_paste"),
        NectarIconSpec(Close, "ic_close", "close"),
        NectarIconSpec(OpenExternal, "ic_open_external", "open_in_new", autoMirrored = true),
        NectarIconSpec(Send, "ic_send", "send", autoMirrored = true),
        NectarIconSpec(Desktop, "ic_desktop", "desktop_windows"),
        NectarIconSpec(Dashboard, "ic_dashboard", "dashboard"),
        NectarIconSpec(Schedule, "ic_schedule", "schedule"),
        NectarIconSpec(Videocam, "ic_videocam", "videocam"),
        NectarIconSpec(Folder, "ic_folder", "folder"),
        NectarIconSpec(FolderOpen, "ic_folder_open", "folder_open"),
        NectarIconSpec(Mic, "ic_mic", "mic"),
        NectarIconSpec(MicFilled, "ic_mic_filled", "mic", filled = true),
        NectarIconSpec(MicOff, "ic_mic_off", "mic_off"),
        NectarIconSpec(MicOffFilled, "ic_mic_off_filled", "mic_off", filled = true),
        NectarIconSpec(Notifications, "ic_notifications", "notifications"),
        NectarIconSpec(NotificationsActive, "ic_notifications_active", "notifications_active", filled = true),
        NectarIconSpec(Speaker, "ic_speaker", "volume_up", autoMirrored = true),
        NectarIconSpec(SpeakerFilled, "ic_speaker_filled", "volume_up", filled = true, autoMirrored = true),
        NectarIconSpec(VolumeDown, "ic_volume_down", "volume_down", autoMirrored = true),
        NectarIconSpec(SoundOff, "ic_sound_off", "volume_off", autoMirrored = true),
        NectarIconSpec(SoundOffFilled, "ic_sound_off_filled", "volume_off", filled = true, autoMirrored = true),
        NectarIconSpec(Link, "ic_link", "link"),
        NectarIconSpec(ExpandMore, "ic_expand_more", "expand_more"),
        NectarIconSpec(ChevronRight, "ic_chevron_right", "chevron_right", autoMirrored = true),
        NectarIconSpec(Check, "ic_check", "check"),
        NectarIconSpec(CheckLight, "ic_check_light", "check", weight = 300),
        NectarIconSpec(Lock, "ic_lock", "lock"),
        NectarIconSpec(Window, "ic_web_asset", "web_asset"),
        NectarIconSpec(Camera, "ic_photo_camera", "photo_camera"),
        NectarIconSpec(Keyboard, "ic_keyboard", "keyboard"),
        NectarIconSpec(KeyboardFilled, "ic_keyboard_filled", "keyboard", filled = true),
        NectarIconSpec(Language, "ic_language", "language"),
        NectarIconSpec(TextFields, "ic_text_fields", "text_fields"),
        NectarIconSpec(Apps, "ic_apps", "apps"),
        NectarIconSpec(Terminal, "ic_terminal", "terminal"),
        NectarIconSpec(ToggleOff, "ic_toggle_off", "toggle_off"),
        NectarIconSpec(ToggleOn, "ic_toggle_on", "toggle_on", filled = true),
        NectarIconSpec(Bolt, "ic_bolt", "bolt"),
        NectarIconSpec(BatteryFull, "ic_battery_full", "battery_full"),
        NectarIconSpec(Star, "ic_star", "star"),
        NectarIconSpec(Power, "ic_power", "power_settings_new"),
        NectarIconSpec(ZoomIn, "ic_zoom_in", "zoom_in"),
        NectarIconSpec(ZoomOut, "ic_zoom_out", "zoom_out"),
        NectarIconSpec(MagnifierOff, "ic_search_off", "search_off"),
        NectarIconSpec(TouchApp, "ic_touch_app", "touch_app"),
        NectarIconSpec(MouseCursor, "ic_mouse_cursor", "arrow_selector_tool"),
        NectarIconSpec(MouseCursorFilled, "ic_mouse_cursor_filled", "arrow_selector_tool", filled = true),
        NectarIconSpec(LeftClick, "ic_left_click", "left_click"),
        NectarIconSpec(RightClick, "ic_right_click", "right_click"),
        NectarIconSpec(Copy, "ic_copy", "content_copy"),
        NectarIconSpec(TaskView, "ic_task_view", "view_quilt"),
        NectarIconSpec(Undo, "ic_undo", "undo", autoMirrored = true),
        NectarIconSpec(KeyboardReturn, "ic_keyboard_return", "keyboard_return", autoMirrored = true),
        NectarIconSpec(Backspace, "ic_backspace", "backspace", autoMirrored = true),
        NectarIconSpec(Fullscreen, "ic_fullscreen", "fullscreen"),
        NectarIconSpec(FullscreenExit, "ic_fullscreen_exit", "fullscreen_exit"),
        NectarIconSpec(ArrowLeft, "ic_arrow_left", "arrow_back"),
        NectarIconSpec(ArrowUp, "ic_arrow_up", "arrow_upward"),
        NectarIconSpec(ArrowDown, "ic_arrow_down", "arrow_downward"),
        NectarIconSpec(ArrowRight, "ic_arrow_right", "arrow_forward"),
        NectarIconSpec(Edit, "ic_edit", "edit"),
        NectarIconSpec(Redo, "ic_redo", "redo", autoMirrored = true),
        NectarIconSpec(DragIndicator, "ic_drag_indicator", "drag_indicator"),
        NectarIconSpec(VisibilityOff, "ic_visibility_off", "visibility_off"),
        NectarIconSpec(Tune, "ic_tune", "tune"),
        NectarIconSpec(LockOpen, "ic_lock_open", "lock_open_right"),
        NectarIconSpec(DarkMode, "ic_dark_mode", "dark_mode"),
        NectarIconSpec(Restart, "ic_restart", "restart_alt"),
        NectarIconSpec(History, "ic_history", "history"),
        NectarIconSpec(Wifi, "ic_wifi", "wifi"),
        NectarIconSpec(WidgetBell, "ic_widget_bell", "notifications"),
        NectarIconSpec(WidgetChevron, "ic_widget_chevron", "expand_more"),
        NectarIconSpec(WidgetClip, "ic_widget_clip", "content_paste"),
        NectarIconSpec(WidgetFile, "ic_widget_file", "description"),
        NectarIconSpec(WidgetPc, "ic_widget_pc", "desktop_windows"),
        NectarIconSpec(WidgetPower, "ic_widget_power", "power_settings_new"),
        NectarIconSpec(WidgetSend, "ic_widget_send", "send", autoMirrored = true),
        NectarIconSpec(Pref.Power, "ic_settings_power", "bolt", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Notifications, "ic_settings_notifications", "notifications", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Calls, "ic_settings_calls", "call", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Clipboard, "ic_settings_clipboard", "content_paste", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Files, "ic_settings_files", "folder", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Screen, "ic_settings_screen", "desktop_windows", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Sound, "ic_settings_sound", "volume_up", opsz = 24, weight = 300, autoMirrored = true),
        NectarIconSpec(Pref.Connection, "ic_settings_connection", "wifi", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Battery, "ic_settings_battery", "battery_full", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Appearance, "ic_settings_appearance", "palette", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Privacy, "ic_settings_privacy", "shield", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Help, "ic_settings_help", "help", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Pc, "ic_settings_pc", "computer", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Phone, "ic_settings_phone", "smartphone", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Add, "ic_settings_add", "add", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Name, "ic_settings_name", "label", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Search, "ic_settings_search", "search", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Chevron, "ic_settings_chevron", "chevron_right", opsz = 24, weight = 300, autoMirrored = true),
        NectarIconSpec(Pref.Warning, "ic_settings_warning", "warning", opsz = 24, weight = 300),
        NectarIconSpec(Pref.CheckCircle, "ic_settings_check_circle", "check_circle", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Report, "ic_settings_report", "flag", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Reports, "ic_settings_reports", "forum", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Guide, "ic_settings_guide", "menu_book", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Walkthrough, "ic_settings_walkthrough", "play_circle", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Language, "ic_settings_language", "language", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Apps, "ic_settings_apps", "apps", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Mic, "ic_settings_mic", "mic", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Camera, "ic_settings_camera", "videocam", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Link, "ic_settings_link", "link", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Fingerprint, "ic_settings_fingerprint", "fingerprint", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Away, "ic_settings_away", "location_on", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Open, "ic_settings_open", "open_in_new", opsz = 24, weight = 300, autoMirrored = true),
        NectarIconSpec(Pref.Info, "ic_settings_info", "info", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Expand, "ic_settings_expand", "expand_more", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Close, "ic_settings_close", "close", opsz = 24, weight = 300),
        NectarIconSpec(Pref.Back, "ic_settings_back", "arrow_back", opsz = 24, weight = 300, autoMirrored = true),
    )

    private val specByResId: Map<Int, NectarIconSpec> = allSpecs.associateBy { it.resId }

    /** Whether [resId] mirrors automatically in RTL layouts (`android:autoMirrored="true"`). */
    fun shouldMirrorInRtl(@DrawableRes resId: Int): Boolean = specByResId[resId]?.autoMirrored == true
}
