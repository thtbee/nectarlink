// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.icons

import androidx.annotation.DrawableRes
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.home.HomeCardIds
import app.nectarlink.android.ui.home.homeCardIcon
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element
import java.io.File
import javax.xml.parsers.DocumentBuilderFactory

/**
 * Verifies Android's unified Material Symbols Rounded icon set:
 * filled state mappings, RTL auto-mirroring rules, QS tile manifest wiring,
 * Settings light weight, and knockout-C monochrome launcher & notification marks.
 */
class NectarIconsTest {

    /** Metadata for one Material Symbols Rounded vector drawable in the Android set. */
    private data class NectarIconSpec(
        @DrawableRes val resId: Int,
        val drawableName: String,
        val materialName: String,
        val opsz: Int = 20,
        val weight: Int = 400,
        val filled: Boolean = false,
        val autoMirrored: Boolean = false,
    )

    /** Every Material Symbols Rounded drawable shipped on Android, with mirroring & weight metadata. */
    private val allSpecs: List<NectarIconSpec> = listOf(
        NectarIconSpec(NectarIcons.Back, "ic_back", "arrow_back", opsz = 24, autoMirrored = true),
        NectarIconSpec(NectarIcons.QrScanner, "ic_qr", "qr_code_scanner", opsz = 24),
        NectarIconSpec(NectarIcons.Refresh, "ic_refresh", "refresh", opsz = 24),
        // The app's own rounder megaphone, as on the PC, not Material's campaign (#1273).
        NectarIconSpec(NectarIcons.WhatsNew, "ic_whats_new", "campaign", opsz = 24, autoMirrored = true),
        NectarIconSpec(NectarIcons.Gamepad, "ic_gamepad", "sports_esports", opsz = 24),
        NectarIconSpec(NectarIcons.MoreVertical, "ic_more_vertical", "more_vert", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Add, "ic_add", "add", opsz = 24),
        NectarIconSpec(NectarIcons.Share, "ic_share", "share", opsz = 24),
        NectarIconSpec(NectarIcons.File, "ic_description", "description", opsz = 24),
        NectarIconSpec(NectarIcons.Music, "ic_music", "music_note", opsz = 24),
        NectarIconSpec(NectarIcons.PriorityHigh, "ic_priority_high", "priority_high", opsz = 24),
        NectarIconSpec(NectarIcons.Home, "ic_home", "home"),
        NectarIconSpec(NectarIcons.HomeFilled, "ic_home_filled", "home", filled = true),
        NectarIconSpec(NectarIcons.Settings, "ic_settings", "settings"),
        NectarIconSpec(NectarIcons.SettingsFilled, "ic_settings_filled", "settings", filled = true),
        NectarIconSpec(NectarIcons.Play, "ic_play", "play_arrow", opsz = 24, filled = true),
        NectarIconSpec(NectarIcons.Pause, "ic_pause", "pause", opsz = 24, filled = true),
        NectarIconSpec(NectarIcons.SkipNext, "ic_skip_next", "skip_next", opsz = 24, filled = true),
        NectarIconSpec(NectarIcons.SkipPrevious, "ic_skip_previous", "skip_previous", opsz = 24, filled = true),
        NectarIconSpec(NectarIcons.FastForward, "ic_fast_forward", "fast_forward", opsz = 24, filled = true),
        NectarIconSpec(NectarIcons.FastRewind, "ic_fast_rewind", "fast_rewind", opsz = 24, filled = true),
        NectarIconSpec(NectarIcons.QsClipboard, "ic_qs_clipboard", "content_paste", opsz = 24),
        NectarIconSpec(NectarIcons.QsUsb, "ic_qs_usb", "usb", opsz = 24),
        NectarIconSpec(NectarIcons.Chat, "ic_chat", "chat", autoMirrored = true),
        NectarIconSpec(NectarIcons.Clipboard, "ic_clipboard", "content_paste"),
        NectarIconSpec(NectarIcons.Close, "ic_close", "close"),
        NectarIconSpec(NectarIcons.OpenExternal, "ic_open_external", "open_in_new", autoMirrored = true),
        NectarIconSpec(NectarIcons.Send, "ic_send", "send", autoMirrored = true),
        NectarIconSpec(NectarIcons.Desktop, "ic_desktop", "desktop_windows"),
        NectarIconSpec(NectarIcons.Dashboard, "ic_dashboard", "dashboard"),
        NectarIconSpec(NectarIcons.Schedule, "ic_schedule", "schedule"),
        NectarIconSpec(NectarIcons.Videocam, "ic_videocam", "videocam"),
        NectarIconSpec(NectarIcons.Folder, "ic_folder", "folder"),
        NectarIconSpec(NectarIcons.FolderOpen, "ic_folder_open", "folder_open"),
        NectarIconSpec(NectarIcons.Mic, "ic_mic", "mic"),
        NectarIconSpec(NectarIcons.MicFilled, "ic_mic_filled", "mic", filled = true),
        NectarIconSpec(NectarIcons.MicOff, "ic_mic_off", "mic_off"),
        NectarIconSpec(NectarIcons.MicOffFilled, "ic_mic_off_filled", "mic_off", filled = true),
        NectarIconSpec(NectarIcons.Notifications, "ic_notifications", "notifications"),
        NectarIconSpec(NectarIcons.NotificationsActive, "ic_notifications_active", "notifications_active", filled = true),
        NectarIconSpec(NectarIcons.Speaker, "ic_speaker", "volume_up", autoMirrored = true),
        NectarIconSpec(NectarIcons.SpeakerFilled, "ic_speaker_filled", "volume_up", filled = true, autoMirrored = true),
        NectarIconSpec(NectarIcons.VolumeDown, "ic_volume_down", "volume_down", autoMirrored = true),
        NectarIconSpec(NectarIcons.SoundOff, "ic_sound_off", "volume_off", autoMirrored = true),
        NectarIconSpec(NectarIcons.SoundOffFilled, "ic_sound_off_filled", "volume_off", filled = true, autoMirrored = true),
        NectarIconSpec(NectarIcons.Link, "ic_link", "link"),
        NectarIconSpec(NectarIcons.ExpandMore, "ic_expand_more", "expand_more"),
        NectarIconSpec(NectarIcons.ChevronRight, "ic_chevron_right", "chevron_right", autoMirrored = true),
        NectarIconSpec(NectarIcons.Check, "ic_check", "check"),
        NectarIconSpec(NectarIcons.CheckLight, "ic_check_light", "check", weight = 300),
        NectarIconSpec(NectarIcons.Lock, "ic_lock", "lock"),
        NectarIconSpec(NectarIcons.Window, "ic_web_asset", "web_asset"),
        NectarIconSpec(NectarIcons.Camera, "ic_photo_camera", "photo_camera"),
        NectarIconSpec(NectarIcons.Keyboard, "ic_keyboard", "keyboard"),
        NectarIconSpec(NectarIcons.KeyboardFilled, "ic_keyboard_filled", "keyboard", filled = true),
        NectarIconSpec(NectarIcons.Language, "ic_language", "language"),
        NectarIconSpec(NectarIcons.TextFields, "ic_text_fields", "text_fields"),
        NectarIconSpec(NectarIcons.Apps, "ic_apps", "apps"),
        NectarIconSpec(NectarIcons.Terminal, "ic_terminal", "terminal"),
        NectarIconSpec(NectarIcons.ToggleOff, "ic_toggle_off", "toggle_off"),
        NectarIconSpec(NectarIcons.ToggleOn, "ic_toggle_on", "toggle_on", filled = true),
        NectarIconSpec(NectarIcons.Bolt, "ic_bolt", "bolt"),
        NectarIconSpec(NectarIcons.BatteryFull, "ic_battery_full", "battery_full"),
        NectarIconSpec(NectarIcons.Star, "ic_star", "star"),
        NectarIconSpec(NectarIcons.Power, "ic_power", "power_settings_new"),
        NectarIconSpec(NectarIcons.ZoomIn, "ic_zoom_in", "zoom_in"),
        NectarIconSpec(NectarIcons.ZoomOut, "ic_zoom_out", "zoom_out"),
        NectarIconSpec(NectarIcons.MagnifierOff, "ic_search_off", "search_off"),
        NectarIconSpec(NectarIcons.TouchApp, "ic_touch_app", "touch_app"),
        NectarIconSpec(NectarIcons.MouseCursorFilled, "ic_mouse_cursor_filled", "arrow_selector_tool", filled = true),
        NectarIconSpec(NectarIcons.LeftClick, "ic_left_click", "left_click"),
        NectarIconSpec(NectarIcons.RightClick, "ic_right_click", "right_click"),
        NectarIconSpec(NectarIcons.Copy, "ic_copy", "content_copy"),
        NectarIconSpec(NectarIcons.TaskView, "ic_task_view", "view_quilt"),
        NectarIconSpec(NectarIcons.Undo, "ic_undo", "undo", autoMirrored = true),
        NectarIconSpec(NectarIcons.KeyboardReturn, "ic_keyboard_return", "keyboard_return", autoMirrored = true),
        NectarIconSpec(NectarIcons.Backspace, "ic_backspace", "backspace", autoMirrored = true),
        NectarIconSpec(NectarIcons.Fullscreen, "ic_fullscreen", "fullscreen"),
        NectarIconSpec(NectarIcons.FullscreenExit, "ic_fullscreen_exit", "fullscreen_exit"),
        NectarIconSpec(NectarIcons.ArrowLeft, "ic_arrow_left", "arrow_back"),
        NectarIconSpec(NectarIcons.ArrowUp, "ic_arrow_up", "arrow_upward"),
        NectarIconSpec(NectarIcons.ArrowDown, "ic_arrow_down", "arrow_downward"),
        NectarIconSpec(NectarIcons.ArrowRight, "ic_arrow_right", "arrow_forward"),
        NectarIconSpec(NectarIcons.Edit, "ic_edit", "edit"),
        NectarIconSpec(NectarIcons.Redo, "ic_redo", "redo", autoMirrored = true),
        NectarIconSpec(NectarIcons.DragIndicator, "ic_drag_indicator", "drag_indicator"),
        NectarIconSpec(NectarIcons.VisibilityOff, "ic_visibility_off", "visibility_off"),
        NectarIconSpec(NectarIcons.Tune, "ic_tune", "tune"),
        NectarIconSpec(NectarIcons.LockOpen, "ic_lock_open", "lock_open_right"),
        NectarIconSpec(NectarIcons.DarkMode, "ic_dark_mode", "dark_mode"),
        NectarIconSpec(NectarIcons.Restart, "ic_restart", "restart_alt"),
        NectarIconSpec(NectarIcons.History, "ic_history", "history"),
        NectarIconSpec(NectarIcons.Wifi, "ic_wifi", "wifi"),
        NectarIconSpec(NectarIcons.WidgetBell, "ic_widget_bell", "notifications"),
        NectarIconSpec(NectarIcons.WidgetChevron, "ic_widget_chevron", "expand_more"),
        NectarIconSpec(NectarIcons.WidgetClip, "ic_widget_clip", "content_paste"),
        NectarIconSpec(NectarIcons.WidgetFile, "ic_widget_file", "description"),
        NectarIconSpec(NectarIcons.WidgetPc, "ic_widget_pc", "desktop_windows"),
        NectarIconSpec(NectarIcons.WidgetPower, "ic_widget_power", "power_settings_new"),
        NectarIconSpec(NectarIcons.WidgetSend, "ic_widget_send", "send", autoMirrored = true),
        NectarIconSpec(NectarIcons.Pref.Power, "ic_settings_power", "bolt", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Notifications, "ic_settings_notifications", "notifications", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Calls, "ic_settings_calls", "call", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Clipboard, "ic_settings_clipboard", "content_paste", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Files, "ic_settings_files", "folder", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Screen, "ic_settings_screen", "desktop_windows", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Sound, "ic_settings_sound", "volume_up", opsz = 24, weight = 300, autoMirrored = true),
        NectarIconSpec(NectarIcons.Pref.Connection, "ic_settings_connection", "wifi", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Battery, "ic_settings_battery", "battery_full", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Appearance, "ic_settings_appearance", "palette", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Privacy, "ic_settings_privacy", "shield", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Help, "ic_settings_help", "help", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Pc, "ic_settings_pc", "computer", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Phone, "ic_settings_phone", "smartphone", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Add, "ic_settings_add", "add", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Name, "ic_settings_name", "label", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Search, "ic_settings_search", "search", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Chevron, "ic_settings_chevron", "chevron_right", opsz = 24, weight = 300, autoMirrored = true),
        NectarIconSpec(NectarIcons.Pref.Warning, "ic_settings_warning", "warning", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.CheckCircle, "ic_settings_check_circle", "check_circle", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Report, "ic_settings_report", "flag", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Reports, "ic_settings_reports", "forum", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Guide, "ic_settings_guide", "menu_book", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Walkthrough, "ic_settings_walkthrough", "play_circle", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Language, "ic_settings_language", "language", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Apps, "ic_settings_apps", "apps", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Mic, "ic_settings_mic", "mic", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Camera, "ic_settings_camera", "videocam", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Link, "ic_settings_link", "link", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Fingerprint, "ic_settings_fingerprint", "fingerprint", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Away, "ic_settings_away", "location_on", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Open, "ic_settings_open", "open_in_new", opsz = 24, weight = 300, autoMirrored = true),
        NectarIconSpec(NectarIcons.Pref.Expand, "ic_settings_expand", "expand_more", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Close, "ic_settings_close", "close", opsz = 24, weight = 300),
        NectarIconSpec(NectarIcons.Pref.Back, "ic_settings_back", "arrow_back", opsz = 24, weight = 300, autoMirrored = true),
    )

    private val specByResId: Map<Int, NectarIconSpec> = allSpecs.associateBy { it.resId }

    private fun shouldMirrorInRtl(@DrawableRes resId: Int): Boolean = specByResId[resId]?.autoMirrored == true

    private val mainDir: File = listOf(File("src/main"), File("app/src/main"), File("android/app/src/main"))
        .firstOrNull { it.isDirectory }
        ?: error("Could not locate src/main from ${File(".").absolutePath}")

    private fun parseXml(relativePath: String): Element {
        val file = File(mainDir, relativePath)
        assertTrue("Expected $relativePath to exist", file.isFile)
        return DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(file).documentElement
    }

    @Test
    fun `dock tabs use filled icons when selected and outlined when unselected`() {
        assertEquals(R.drawable.ic_home_filled, NectarIcons.forTab(NavTabIcon.Home, selected = true))
        assertEquals(R.drawable.ic_home, NectarIcons.forTab(NavTabIcon.Home, selected = false))
        assertEquals(R.drawable.ic_settings_filled, NectarIcons.forTab(NavTabIcon.Settings, selected = true))
        assertEquals(R.drawable.ic_settings, NectarIcons.forTab(NavTabIcon.Settings, selected = false))
        assertNotEquals(
            NectarIcons.forTab(NavTabIcon.Home, selected = true),
            NectarIcons.forTab(NavTabIcon.Home, selected = false),
        )
        assertNotEquals(
            NectarIcons.forTab(NavTabIcon.Settings, selected = true),
            NectarIcons.forTab(NavTabIcon.Settings, selected = false),
        )
    }

    @Test
    fun `toggles switch both glyph and filled state`() {
        assertEquals(R.drawable.ic_pause, NectarIcons.forPlayback(playing = true))
        assertEquals(R.drawable.ic_play, NectarIcons.forPlayback(playing = false))

        assertEquals(R.drawable.ic_sound_off_filled, NectarIcons.forMute(muted = true))
        assertEquals(R.drawable.ic_sound_off, NectarIcons.forMute(muted = true, filledWhenMuted = false))
        assertEquals(R.drawable.ic_speaker, NectarIcons.forMute(muted = false))

        assertEquals(R.drawable.ic_speaker_filled, NectarIcons.forSpeakerActive(active = true))
        assertEquals(R.drawable.ic_speaker, NectarIcons.forSpeakerActive(active = false))

        assertEquals(R.drawable.ic_mic, NectarIcons.forMic(muted = false, active = false))
        assertEquals(R.drawable.ic_mic_filled, NectarIcons.forMic(muted = false, active = true))
        assertEquals(R.drawable.ic_mic_off, NectarIcons.forMic(muted = true, active = false))
        assertEquals(R.drawable.ic_mic_off_filled, NectarIcons.forMic(muted = true, active = true))

        assertEquals(R.drawable.ic_notifications_active, NectarIcons.forRing(ringing = true))
        assertEquals(R.drawable.ic_notifications, NectarIcons.forRing(ringing = false))

        assertEquals(R.drawable.ic_mouse_cursor_filled, NectarIcons.forMirrorMode(mouseMode = true))
        assertEquals(R.drawable.ic_touch_app, NectarIcons.forMirrorMode(mouseMode = false))

        assertEquals(R.drawable.ic_keyboard_filled, NectarIcons.forKeyboard(open = true))
        assertEquals(R.drawable.ic_keyboard, NectarIcons.forKeyboard(open = false))

        assertEquals(R.drawable.ic_fullscreen_exit, NectarIcons.forFullScreen(isFullScreen = true))
        assertEquals(R.drawable.ic_fullscreen, NectarIcons.forFullScreen(isFullScreen = false))
    }

    @Test
    fun `deck icon mapping matches desktop metaphors and highlighted filled states`() {
        assertEquals(R.drawable.ic_play, NectarIcons.forDeckIcon("play"))
        assertEquals(R.drawable.ic_play, NectarIcons.forDeckIcon("play_pause"))
        assertEquals(R.drawable.ic_pause, NectarIcons.forDeckIcon("pause"))
        assertEquals(R.drawable.ic_skip_next, NectarIcons.forDeckIcon("skip_next"))
        assertEquals(R.drawable.ic_skip_next, NectarIcons.forDeckIcon("next"))
        assertEquals(R.drawable.ic_skip_previous, NectarIcons.forDeckIcon("skip_previous"))
        assertEquals(R.drawable.ic_skip_previous, NectarIcons.forDeckIcon("prev"))
        assertEquals(R.drawable.ic_speaker, NectarIcons.forDeckIcon("volume_up"))
        assertEquals(R.drawable.ic_volume_down, NectarIcons.forDeckIcon("volume_down"))
        assertEquals(R.drawable.ic_sound_off, NectarIcons.forDeckIcon("volume_off", highlighted = false))
        assertEquals(R.drawable.ic_sound_off_filled, NectarIcons.forDeckIcon("volume_off", highlighted = true))
        assertEquals(R.drawable.ic_sound_off_filled, NectarIcons.forDeckIcon("volume_mute", highlighted = true))
        assertEquals(R.drawable.ic_mic, NectarIcons.forDeckIcon("mic", highlighted = false))
        assertEquals(R.drawable.ic_mic_filled, NectarIcons.forDeckIcon("mic", highlighted = true))
        assertEquals(R.drawable.ic_mic_off, NectarIcons.forDeckIcon("mic_off", highlighted = false))
        assertEquals(R.drawable.ic_mic_off_filled, NectarIcons.forDeckIcon("mic_off", highlighted = true))
        assertEquals(R.drawable.ic_web_asset, NectarIcons.forDeckIcon("switch_window"))
        assertEquals(R.drawable.ic_web_asset, NectarIcons.forDeckIcon("window"))
        assertEquals(R.drawable.ic_web_asset, NectarIcons.forDeckIcon("windows"))
        assertEquals(R.drawable.ic_photo_camera, NectarIcons.forDeckIcon("screenshot"))
        assertEquals(R.drawable.ic_photo_camera, NectarIcons.forDeckIcon("camera"))
        assertEquals(R.drawable.ic_keyboard, NectarIcons.forDeckIcon("shortcut"))
        assertEquals(R.drawable.ic_apps, NectarIcons.forDeckIcon("app"))
        assertEquals(R.drawable.ic_apps, NectarIcons.forDeckIcon("rocket"))
        assertEquals(R.drawable.ic_toggle_off, NectarIcons.forDeckIcon("toggle"))
        assertEquals(R.drawable.ic_toggle_on, NectarIcons.forDeckIcon("toggle_on"))
        assertEquals(R.drawable.ic_bolt, NectarIcons.forDeckIcon("spark"))
        assertEquals(R.drawable.ic_bolt, NectarIcons.forDeckIcon("sparkle"))
        assertEquals(R.drawable.ic_bolt, NectarIcons.forDeckIcon("bolt"))
        assertEquals(R.drawable.ic_power, NectarIcons.forDeckIcon("power"))
        assertEquals(R.drawable.ic_power, NectarIcons.forDeckIcon("unknown_key"))
    }

    @Test
    fun `rtl mirroring rules include directional ui icons and exclude media and physical keys`() {
        val mirrored = listOf(
            NectarIcons.Back,
            NectarIcons.Send,
            NectarIcons.WidgetSend,
            NectarIcons.OpenExternal,
            NectarIcons.Chat,
            NectarIcons.ChevronRight,
            NectarIcons.WhatsNew,
            NectarIcons.Speaker,
            NectarIcons.SpeakerFilled,
            NectarIcons.VolumeDown,
            NectarIcons.SoundOff,
            NectarIcons.SoundOffFilled,
            NectarIcons.Undo,
            NectarIcons.Redo,
            NectarIcons.KeyboardReturn,
            NectarIcons.Backspace,
        )
        for (resId in mirrored) {
            assertTrue("Expected directional icon $resId to auto-mirror in RTL", shouldMirrorInRtl(resId))
        }

        val notMirrored = listOf(
            NectarIcons.Play,
            NectarIcons.Pause,
            NectarIcons.SkipNext,
            NectarIcons.SkipPrevious,
            NectarIcons.FastForward,
            NectarIcons.FastRewind,
            NectarIcons.ArrowLeft,
            NectarIcons.ArrowUp,
            NectarIcons.ArrowDown,
            NectarIcons.ArrowRight,
            NectarIcons.LeftClick,
            NectarIcons.RightClick,
            NectarIcons.Home,
            NectarIcons.Settings,
            NectarIcons.Close,
            NectarIcons.Refresh,
            NectarIcons.Restart,
            NectarIcons.History,
            NectarIcons.DragIndicator,
            NectarIcons.Check,
            NectarIcons.CheckLight,
            NectarIcons.QsClipboard,
            NectarIcons.QsUsb,
        )
        for (resId in notMirrored) {
            assertFalse("Expected icon $resId NOT to mirror in RTL", shouldMirrorInRtl(resId))
        }
    }

    @Test
    fun `every registered drawable xml matches its spec mirroring and filled outline rules`() {
        assertEquals(
            "Duplicate resource IDs in allSpecs",
            allSpecs.size,
            allSpecs.map { it.resId }.toSet().size,
        )
        for (spec in allSpecs) {
            val root = parseXml("res/drawable/${spec.drawableName}.xml")
            assertEquals("vector", root.tagName)
            assertEquals("960", root.getAttribute("android:viewportWidth"))
            assertEquals("960", root.getAttribute("android:viewportHeight"))
            assertEquals(
                "autoMirrored mismatch on ${spec.drawableName}",
                spec.autoMirrored,
                root.getAttribute("android:autoMirrored") == "true",
            )
            val paths = root.getElementsByTagName("path")
            assertTrue("${spec.drawableName} must contain at least one path", paths.length > 0)
            for (i in 0 until paths.length) {
                val p = paths.item(i) as Element
                assertEquals(
                    "${spec.drawableName} must use filled Material outline, not strokeColor",
                    "",
                    p.getAttribute("android:strokeColor"),
                )
                assertTrue(
                    "${spec.drawableName} must define android:fillColor",
                    p.getAttribute("android:fillColor").isNotEmpty(),
                )
            }
        }
    }

    @Test
    fun `home card previews use registered icons from the shared set`() {
        val registered = allSpecs.map { it.resId }.toSet()
        val cards = listOf(
            HomeCardIds.PC,
            HomeCardIds.PEER,
            HomeCardIds.NOW_PLAYING,
            HomeCardIds.CONTROL,
            HomeCardIds.SEND,
            HomeCardIds.SOUND,
            HomeCardIds.SYSTEM_POWER,
            HomeCardIds.LOCAL_SEND,
            HomeCardIds.CLIPBOARD,
            HomeCardIds.TIMELINE,
        )
        for (card in cards) {
            assertTrue("Home card $card must use a NectarIcons drawable", homeCardIcon(card) in registered)
        }
        assertEquals(NectarIcons.Dashboard, homeCardIcon(HomeCardIds.CONTROL))
        assertEquals(NectarIcons.Send, homeCardIcon(HomeCardIds.SEND))
    }

    @Test
    fun `settings surface icons stay at light weight 300`() {
        val byName = allSpecs.associateBy { it.drawableName }
        assertEquals(300, byName.getValue("ic_more_vertical").weight)
        assertEquals(300, byName.getValue("ic_check_light").weight)
        assertEquals(400, byName.getValue("ic_check").weight)
        assertEquals(400, byName.getValue("ic_home").weight)
        assertEquals(400, byName.getValue("ic_settings").weight)
    }

    @Test
    fun `qs tile icons are white and wired into the manifest`() {
        for (name in listOf("ic_qs_clipboard", "ic_qs_usb")) {
            val root = parseXml("res/drawable/$name.xml")
            val path = root.getElementsByTagName("path").item(0) as Element
            assertEquals("#FFFFFFFF", path.getAttribute("android:fillColor"))
        }

        val manifest = parseXml("AndroidManifest.xml")
        val services = manifest.getElementsByTagName("service")
        val iconsByService = mutableMapOf<String, String>()
        for (i in 0 until services.length) {
            val el = services.item(i) as Element
            iconsByService[el.getAttribute("android:name")] = el.getAttribute("android:icon")
        }
        assertEquals("@drawable/ic_qs_clipboard", iconsByService[".clipboard.ClipboardTileService"])
        assertEquals("@drawable/ic_qs_usb", iconsByService[".service.UsbOnlyTileService"])
    }

    @Test
    fun `launcher foreground keeps mark scaled inside the Material keyline`() {
        val fg = parseXml("res/drawable/ic_launcher_foreground.xml")
        val fgGroup = fg.getElementsByTagName("group").item(0) as Element
        assertEquals("0.58", fgGroup.getAttribute("android:scaleX"))
        assertEquals("0.58", fgGroup.getAttribute("android:scaleY"))
        assertEquals("-25", fgGroup.getAttribute("android:rotation"))
    }

    @Test
    fun `launcher monochrome and notification icons use knockout c filled paths and approved scales`() {
        val mono = parseXml("res/drawable/ic_launcher_monochrome.xml")
        val monoGroup = mono.getElementsByTagName("group").item(0) as Element
        assertEquals("0.55", monoGroup.getAttribute("android:scaleX"))
        assertEquals("0.55", monoGroup.getAttribute("android:scaleY"))
        val monoPaths = mono.getElementsByTagName("path")
        assertEquals(3, monoPaths.length)
        for (i in 0 until monoPaths.length) {
            val p = monoPaths.item(i) as Element
            assertEquals("#FFFFFFFF", p.getAttribute("android:fillColor"))
            assertEquals("", p.getAttribute("android:strokeColor"))
        }

        val notif = parseXml("res/drawable/ic_notification.xml")
        val notifGroup = notif.getElementsByTagName("group").item(0) as Element
        assertEquals("0.96", notifGroup.getAttribute("android:scaleX"))
        assertEquals("0.96", notifGroup.getAttribute("android:scaleY"))
        val notifPaths = notif.getElementsByTagName("path")
        assertEquals(3, notifPaths.length)
        for (i in 0 until notifPaths.length) {
            val p = notifPaths.item(i) as Element
            assertEquals("#FFFFFFFF", p.getAttribute("android:fillColor"))
            assertEquals("", p.getAttribute("android:strokeColor"))
        }
    }

    @Test
    fun `icon size ramp tokens follow the design spec`() {
        assertEquals(12.dp, NectarIconSize.TwoXs)
        assertEquals(16.dp, NectarIconSize.Xs)
        assertEquals(18.dp, NectarIconSize.Sm)
        assertEquals(20.dp, NectarIconSize.Md)
        assertEquals(24.dp, NectarIconSize.Lg)
        assertEquals(32.dp, NectarIconSize.Xl)
        assertEquals(40.dp, NectarIconSize.TwoXl)
    }
}
