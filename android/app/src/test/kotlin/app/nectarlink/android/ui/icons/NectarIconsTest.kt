// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.icons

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
            assertTrue("Expected directional icon $resId to auto-mirror in RTL", NectarIcons.shouldMirrorInRtl(resId))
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
            NectarIcons.Usb,
        )
        for (resId in notMirrored) {
            assertFalse("Expected icon $resId NOT to mirror in RTL", NectarIcons.shouldMirrorInRtl(resId))
        }
    }

    @Test
    fun `every registered drawable xml matches its spec mirroring and filled outline rules`() {
        assertEquals(
            "Duplicate resource IDs in NectarIcons.allSpecs",
            NectarIcons.allSpecs.size,
            NectarIcons.allSpecs.map { it.resId }.toSet().size,
        )
        for (spec in NectarIcons.allSpecs) {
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
        val registered = NectarIcons.allSpecs.map { it.resId }.toSet()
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
        val byName = NectarIcons.allSpecs.associateBy { it.drawableName }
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
    fun `launcher monochrome and notification icons use knockout c filled paths and approved scales`() {
        val mono = parseXml("res/drawable/ic_launcher_monochrome.xml")
        val monoGroup = mono.getElementsByTagName("group").item(0) as Element
        assertEquals("0.68", monoGroup.getAttribute("android:scaleX"))
        assertEquals("0.68", monoGroup.getAttribute("android:scaleY"))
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
