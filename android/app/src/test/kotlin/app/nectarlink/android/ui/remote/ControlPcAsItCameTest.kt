// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.NectarlinkTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadows.ShadowSystemClock
import java.time.Duration

/** What every button and gesture of Control PC sends while nobody has changed a page: the same as before pages. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w393dp-h873dp-mdpi")
@ConscryptMode(ConscryptMode.Mode.OFF)
class ControlPcAsItCameTest {
    @get:Rule val compose = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private val scene = ControlPcScene(app)

    private fun show(mode: RemoteMode, device: Device = ControlPcScene.pc()) {
        scene.paired(device)
        compose.setContent {
            NectarlinkTheme(Appearance(dynamicColor = false)) {
                CompositionLocalProvider(LocalReducedMotion provides true) {
                    Box(Modifier.fillMaxSize()) {
                        RemoteScreen(
                            device = device, core = scene.core, sensitivity = 1f, onBack = {}, initialMode = mode,
                            defaultResolution = 720, defaultFrameRate = 30,
                        )
                    }
                }
            }
        }
        compose.waitForIdle()
        scene.sent()
    }

    private fun named(id: Int): SemanticsNodeInteraction {
        val name = app.getString(id)
        return compose.onNode((hasText(name) or hasContentDescription(name)) and hasClickAction())
    }

    /** Taps the buttons called [ids] and says what came of each. */
    private fun taps(vararg ids: Int): List<String> = ids.flatMap { id ->
        named(id).performClick()
        compose.waitForIdle()
        scene.sent()
    }

    private fun touches(on: Int, block: TouchInjectionScope.() -> Unit): List<String> {
        compose.onNodeWithContentDescription(app.getString(on)).performTouchInput(block)
        compose.waitForIdle()
        return scene.sent()
    }

    /** [fingers] go down side by side, move by [by] and come up. */
    private fun TouchInjectionScope.swipe(fingers: Int, by: Offset) {
        repeat(fingers) { down(it, center + Offset(30f * it - 45f, 0f)) }
        repeat(10) {
            repeat(fingers) { finger -> updatePointerBy(finger, by / 10f) }
            move(16)
        }
        repeat(fingers) { up(it) }
    }

    @Test
    fun `the Touchpad's buttons and keys`() {
        show(RemoteMode.Touchpad)
        assertEquals(
            listOf("left click", "middle click", "right click"),
            taps(R.string.remote_left_click, R.string.remote_middle_click, R.string.remote_right_click),
        )
        assertEquals(
            listOf("key escape", "key tab", "key left", "key up", "key down", "key right"),
            taps(
                R.string.remote_key_esc_desc, R.string.remote_key_tab, R.string.remote_key_left_desc, R.string.remote_key_up_desc,
                R.string.remote_key_down_desc, R.string.remote_key_right_desc,
            ),
        )
        assertEquals(
            listOf("key ctrl+alt+shift+left", "key left"),
            taps(R.string.remote_key_ctrl, R.string.remote_key_alt, R.string.remote_key_shift, R.string.remote_key_left_desc, R.string.remote_key_left_desc),
        )
        assertEquals(listOf("key right"), taps(R.string.remote_key_win, R.string.remote_key_win, R.string.remote_key_right_desc))
        // A press that isn't quick is still one press, as it lets go.
        assertEquals(listOf("key up"), touches(R.string.remote_key_up_desc) { down(center); advanceEventTime(350); up() })
    }

    @Test
    fun `typing, and the keys that come with it`() {
        show(RemoteMode.Touchpad)
        assertEquals(emptyList<String>(), taps(R.string.remote_keyboard))
        assertEquals(
            listOf("key home", "key end", "key delete", "key copy", "key paste"),
            taps(R.string.remote_key_home, R.string.remote_key_end, R.string.remote_key_del_desc, R.string.remote_key_copy, R.string.remote_key_paste),
        )
        val field = compose.onNode(hasSetTextAction())
        field.performTextInput("hi")
        assertEquals(listOf("text hi"), scene.sent())
        // Copy doesn't use up the Ctrl that waits, the letter does.
        assertEquals(listOf("key copy"), taps(R.string.remote_key_ctrl, R.string.remote_key_copy))
        field.performTextInput("c")
        field.performTextInput("c")
        assertEquals(listOf("key ctrl+c", "text c"), scene.sent())
    }

    @Test
    fun `the pad's gestures on a PC that knows them`() {
        show(RemoteMode.Touchpad)
        val pad = R.string.remote_mode_touchpad
        // The tab is called the same, so the pad is found by its own node.
        fun on(block: TouchInjectionScope.() -> Unit): List<String> {
            // Long after the last touch: a tap and a drag right after it would hold the button.
            ShadowSystemClock.advanceBy(Duration.ofSeconds(1))
            compose.onNode(hasContentDescription(app.getString(pad))).performTouchInput(block)
            compose.waitForIdle()
            return scene.sent()
        }
        assertEquals(listOf("left click"), on { down(center); up() })
        assertEquals(listOf("move"), on { swipe(1, Offset(80f, 0f)) })
        assertEquals(listOf("right click"), on { down(0, center); down(1, center + Offset(40f, 0f)); up(0); up(1) })
        assertEquals(listOf("scroll"), on { swipe(2, Offset(0f, 120f)) })
        assertEquals(listOf("gesture task_view"), on { swipe(3, Offset(0f, -120f)) })
        assertEquals(listOf("gesture show_desktop"), on { swipe(4, Offset(0f, 120f)) })
        assertEquals("switcher_next, then done", listOf("gesture switcher_next", "gesture switcher_done"), on { swipe(3, Offset(40f, 0f)) })
        assertEquals(listOf("gesture desktop_next"), on { swipe(4, Offset(-120f, 0f)) })
        assertEquals(listOf("gesture search"), on { repeat(3) { down(it, center + Offset(30f * it, 0f)) }; repeat(3) { up(it) } })
        assertEquals(listOf("gesture notifications"), on { repeat(4) { down(it, center + Offset(30f * it - 60f, 0f)) }; repeat(4) { up(it) } })
        val zoomed = on {
            down(0, center - Offset(20f, 0f)); down(1, center + Offset(20f, 0f))
            repeat(10) { updatePointerBy(0, Offset(-8f, 0f)); updatePointerBy(1, Offset(8f, 0f)); move(16) }
        } + on { up(0); up(1) }
        assertEquals(setOf("gesture zoom_in"), zoomed.toSet())
    }

    @Test
    fun `on a Mac several fingers scroll, as they did`() {
        show(RemoteMode.Touchpad, ControlPcScene.pc(features = listOf("input.remote"), os = "macos"))
        compose.onNode(hasContentDescription(app.getString(R.string.remote_mode_touchpad))).performTouchInput { swipe(3, Offset(0f, -120f)) }
        compose.waitForIdle()
        assertEquals(listOf("scroll"), scene.sent())
    }

    @Test
    fun `the Air mouse`() {
        show(RemoteMode.AirMouse)
        assertEquals(listOf("left click", "right click"), taps(R.string.remote_left_click, R.string.remote_right_click))
        val pad = compose.onNode(hasContentDescription(app.getString(R.string.remote_mode_air)))
        pad.performTouchInput { down(center); up() }
        pad.performTouchInput { down(0, center); down(1, center + Offset(40f, 0f)); up(0); up(1) }
        compose.waitForIdle()
        assertEquals(listOf("left click", "right click"), scene.sent())
    }

    @Test
    fun `Slides`() {
        show(RemoteMode.Presentation)
        assertEquals(
            listOf("slide next", "slide previous", "slide start", "slide stop", "slide black"),
            taps(R.string.remote_slide_next, R.string.remote_slide_prev, R.string.remote_slide_start, R.string.remote_slide_stop, R.string.remote_slide_black),
        )
        assertEquals(listOf("laser true", "laser false"), touches(R.string.remote_laser_hold) { down(center); up() })
    }

    @Test
    fun `the bar under the PC's screen`() {
        show(RemoteMode.Screen)
        assertEquals(
            listOf("key escape", "key copy", "key paste", "key alt+tab", "key undo"),
            taps(
                R.string.remote_key_esc_desc, R.string.remote_key_copy, R.string.remote_key_paste, R.string.deck_default_switch_window,
                R.string.remote_key_undo,
            ),
        )
    }
}
