// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.remote.pages.Act
import app.nectarlink.android.ui.remote.pages.Moves
import app.nectarlink.android.ui.remote.pages.PadGesture
import app.nectarlink.android.ui.remote.pages.PadOptions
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

/** A pad somebody changed: other gestures, and a finger that moves the page or the arrows. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w393dp-h873dp-mdpi")
@ConscryptMode(ConscryptMode.Mode.OFF)
class PadGesturesTest {
    @get:Rule val compose = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private val scene = ControlPcScene(app)
    private val did = mutableListOf<String>()
    private var options by mutableStateOf(PadOptions())
    private var changed by mutableStateOf(emptyMap<PadGesture, Act>())

    private fun show(gestures: Boolean = true) {
        scene.paired(ControlPcScene.pc(features = if (gestures) listOf("input.remote", "input.gestures") else listOf("input.remote")))
        compose.setContent {
            NectarlinkTheme {
                TouchpadSurface(
                    pcId = "pc", core = scene.core, sensitivity = 1f, onStatus = {}, modifier = Modifier.size(300.dp),
                    use = PadUse(options, changed, onGesture = { did += it.saved }, onArrow = { did += it }, hint = "", tapName = "", secondTapName = ""),
                )
            }
        }
        compose.waitForIdle()
    }

    /** What [touch] did, and what the PC got by itself. */
    private fun does(touch: TouchInjectionScope.() -> Unit): List<String> {
        ShadowSystemClock.advanceBy(Duration.ofSeconds(1))
        compose.onNode(hasContentDescription(app.getString(R.string.remote_mode_touchpad))).performTouchInput(touch)
        compose.waitForIdle()
        return (did.toList() + scene.sent()).also { did.clear() }
    }

    private fun TouchInjectionScope.swipe(fingers: Int, by: Offset) {
        repeat(fingers) { down(it, center + Offset(30f * it - 45f, 0f)) }
        repeat(10) {
            repeat(fingers) { finger -> updatePointerBy(finger, by / 10f) }
            move(16)
        }
        repeat(fingers) { up(it) }
    }

    @Test
    fun `three fingers sideways do something else once a swipe, without the app switcher`() {
        changed = mapOf(PadGesture.LEFT_3 to Act.Named("undo"))
        show()
        assertEquals(listOf("left_3"), does { swipe(3, Offset(-200f, 0f)) })
        assertEquals("the other side has no switcher either", listOf("right_3"), does { swipe(3, Offset(200f, 0f)) })
    }

    @Test
    fun `on a Mac a changed gesture works, and the others with it`() {
        changed = mapOf(PadGesture.UP_3 to Act.Named("copy"))
        show(gestures = false)
        assertEquals(listOf("up_3"), does { swipe(3, Offset(0f, -120f)) })
    }

    @Test
    fun `one finger held still does its own, and lifting it isn't a tap`() {
        changed = mapOf(PadGesture.HOLD to Act.Named("copy"))
        show()
        assertEquals(listOf("tap"), does { down(center); up() })
        // Held for real: the pad tells the time by the clock of touches.
        val held = does { down(center) } + run {
            compose.mainClock.advanceTimeBy(700)
            does { up() }
        }
        assertEquals(1, held.count { it == "hold" })
        assertEquals(0, held.count { it == "tap" })
    }

    @Test
    fun `a finger moves the page or the arrows, and never the pointer`() {
        options = PadOptions(moves = Moves.PAGE)
        show()
        assertEquals(listOf("scroll"), does { swipe(1, Offset(0f, 100f)) })
        compose.runOnUiThread { options = PadOptions(moves = Moves.ARROWS) }
        compose.waitForIdle()
        assertEquals(listOf("right", "right"), does { swipe(1, Offset(75f, 0f)) })
        assertEquals(listOf("up"), does { swipe(1, Offset(0f, -40f)) })
    }

    @Test
    fun `a pinch zooms on and on, but does anything else once`() {
        // The fingers lift after longer than a tap takes.
        fun spread() = does {
            down(0, center - Offset(20f, 0f)); down(1, center + Offset(20f, 0f))
            repeat(10) { updatePointerBy(0, Offset(-8f, 0f)); updatePointerBy(1, Offset(8f, 0f)); move(16) }
        } + does { up(0); up(1) }
        show()
        assertEquals(true, spread().count { it == "spread" } > 1)
        compose.runOnUiThread { changed = mapOf(PadGesture.SPREAD to Act.Named("copy")) }
        compose.waitForIdle()
        assertEquals(listOf("spread"), spread())
    }
}
