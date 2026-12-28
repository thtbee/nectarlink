// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Density
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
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

    private var hidden by mutableStateOf(false)
    private var pad by mutableStateOf(PadSnapshot())
    private var composed = 0

    /** Free screen on the left stick's side. */
    private val onLeft = Offset(200f, 180f)

    private fun show() {
        compose.setContent {
            CompositionLocalProvider(LocalDensity provides Density(1f)) {
                MaterialTheme {
                    SideEffect { composed++ }
                    GamepadSurface(
                        description = "pad",
                        hidden = { hidden },
                        pad = { pad },
                        onTouch = { pad = it },
                        modifier = Modifier.fillMaxSize(),
                    )
                }
            }
        }
        compose.waitForIdle()
    }

    private fun surface() = compose.onNodeWithContentDescription("pad")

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
    }

    @Test
    fun `while the controls hide, a finger that lands presses nothing`() {
        show()
        compose.runOnUiThread { hidden = true }
        surface().performTouchInput {
            down(0, onLeft)
            moveTo(0, onLeft + Offset(200f, 0f))
        }
        compose.runOnIdle { assertTrue(pad.isNeutral) }
        // Shown again with that finger still down: only a new touch counts.
        compose.runOnUiThread { hidden = false }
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
        show()
        val before = composed
        surface().performTouchInput { down(0, onLeft) }
        compose.waitForIdle()
        val centred = surface().captureToImage().toPixelMap()
        surface().performTouchInput {
            for (x in 1..10) moveTo(0, onLeft + Offset(x * 6f, 0f))
        }
        compose.waitForIdle()
        val pushed = surface().captureToImage().toPixelMap()
        // The knob left the middle's left side, and came to the right of it.
        for (x in listOf(-20, 50)) {
            val at = onLeft + Offset(x.toFloat(), 0f)
            assertNotEquals("at $x", centred[at.x.toInt(), at.y.toInt()], pushed[at.x.toInt(), at.y.toInt()])
        }
        assertEquals(before, composed)
    }
}
