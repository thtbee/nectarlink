// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import android.view.HapticFeedbackConstants
import android.view.View
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.NectarlinkTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

/** The on-screen pad with real touches: what it passes on, and when. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w873dp-h393dp-land-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class GamepadSurfaceTest {
    @get:Rule val compose = createComposeRule()

    private var open by mutableStateOf(true)
    private var live by mutableStateOf(true)
    private var pad by mutableStateOf(PadSnapshot())
    private var composed = 0
    private var firstTouches = 0
    private lateinit var view: View
    private val layout = PadLayout(IntSize(873, 393), 1f)

    /** Free screen on the left stick's side. */
    private val onLeft = Offset(200f, 200f)

    private fun show(reduced: Boolean = false) {
        compose.setContent {
            view = LocalView.current
            NectarlinkTheme(Appearance(mode = "light", dynamicColor = false)) {
                CompositionLocalProvider(LocalDensity provides Density(1f), LocalReducedMotion provides reduced) {
                    SideEffect { composed++ }
                    GamepadSurface(
                        description = "pad",
                        layout = layout,
                        live = live,
                        takesTouches = { open },
                        pad = { pad },
                        onTouch = { pad = it },
                        onFirstTouch = { firstTouches++ },
                        modifier = Modifier.fillMaxSize(),
                    )
                }
            }
        }
        compose.waitForIdle()
    }

    private fun surface() = compose.onNodeWithContentDescription("pad")

    private fun draw(): Bitmap =
        Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888).also { view.draw(Canvas(it)) }

    /** The colour drawn at [at]. */
    private fun colorAt(at: Offset): Int = compose.runOnUiThread { draw().getPixel(at.x.toInt(), at.y.toInt()) }

    /** Goes on for [ms] the way a phone does, drawing every frame: the pad only moves on when it's drawn. */
    private fun play(ms: Int) = repeat(ms / 16) {
        compose.mainClock.advanceTimeByFrame()
        compose.runOnUiThread { draw() }
    }

    @Test
    fun `a push on a stick reaches the caller and its lift centres it`() {
        show()
        surface().performTouchInput {
            down(0, onLeft)
            moveTo(0, onLeft + Offset(200f, 0f))
        }
        compose.runOnIdle { assertEquals(PadSnapshot(lx = 32767), pad) }
        surface().performTouchInput { up(0) }
        compose.runOnIdle { assertEquals(PadSnapshot(), pad) }
        assertEquals(1, firstTouches)
    }

    @Test
    fun `while the controls hide, a finger that lands presses nothing`() {
        show()
        compose.runOnUiThread { open = false }
        surface().performTouchInput {
            down(0, onLeft)
            moveTo(0, onLeft + Offset(200f, 0f))
        }
        compose.runOnIdle { assertTrue(pad.isNeutral) }
        // Shown again with that finger still down: only a new touch counts.
        compose.runOnUiThread { open = true }
        surface().performTouchInput { moveTo(0, onLeft + Offset(100f, 0f)) }
        compose.runOnIdle { assertTrue(pad.isNeutral) }
        surface().performTouchInput {
            up(0)
            down(0, onLeft)
            moveTo(0, onLeft + Offset(200f, 0f))
        }
        compose.runOnIdle { assertEquals(PadSnapshot(lx = 32767), pad) }
    }

    @Test
    fun `a moving stick is drawn where the thumb is, without composing anything`() {
        show(reduced = true)
        val before = composed
        surface().performTouchInput { down(0, onLeft) }
        compose.waitForIdle()
        // Beside the knob while it rests, and on it once it's pushed there.
        val beside = onLeft + Offset(40f, 0f)
        val well = colorAt(beside)
        surface().performTouchInput {
            for (x in 1..10) moveTo(0, onLeft + Offset(x * 6f, 0f))
        }
        compose.waitForIdle()
        assertNotEquals(well, colorAt(beside))
        assertEquals(before, composed)
    }

    @Test
    fun `a press is in full colour in its first frame, and the pad comes to rest again`() {
        compose.mainClock.autoAdvance = false
        show()
        play(480)
        val b = layout.faces.first { it.first == PadSnapshot.B }.second + Offset(16f, 0f)
        val resting = colorAt(b)
        compose.runOnUiThread { pad = PadSnapshot(PadSnapshot.B) }
        play(16)
        val pressed = colorAt(b)
        assertNotEquals(resting, pressed)
        play(480)
        assertEquals("the same colour once the shape has arrived", pressed, colorAt(b))
        compose.runOnUiThread { pad = PadSnapshot() }
        play(64)
        val fading = colorAt(b)
        assertTrue("on its way back", fading != pressed && fading != resting)
        play(480)
        assertEquals(resting, colorAt(b))
    }

    @Test
    fun `the strongest of what's newly pressed is felt`() {
        val a = PadSnapshot(PadSnapshot.A)
        assertEquals(HapticFeedbackConstants.VIRTUAL_KEY, padClick(PadSnapshot(), a))
        assertNull("held on", padClick(a, a))
        assertNull("let go", padClick(a, PadSnapshot()))
        assertNull("a stick moves without a word", padClick(PadSnapshot(), PadSnapshot(lx = 32767)))
        assertEquals(HapticFeedbackConstants.CLOCK_TICK, padClick(a, PadSnapshot(PadSnapshot.A or PadSnapshot.UP)))
        assertEquals(HapticFeedbackConstants.VIRTUAL_KEY, padClick(PadSnapshot(), PadSnapshot(PadSnapshot.UP, rt = 64)))
        assertNull("further down", padClick(PadSnapshot(rt = 64), PadSnapshot(rt = 200)))
        assertEquals(HapticFeedbackConstants.LONG_PRESS, padClick(PadSnapshot(), PadSnapshot(PadSnapshot.A or PadSnapshot.LTHUMB)))
    }
}
