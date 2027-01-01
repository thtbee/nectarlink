// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.IntSize
import app.nectarlink.android.R
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.NectarlinkTheme
import app.nectarlink.core.NectarlinkException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** What the PC gets from the Gamepad's own page while somebody arranges the pad. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w873dp-h393dp-land-mdpi")
@ConscryptMode(ConscryptMode.Mode.OFF)
class GamepadArrangingTest {
    @get:Rule val compose = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private val scene = ControlPcScene(app)

    private fun open() {
        val pc = ControlPcScene.pc()
        scene.running()
        scene.paired(pc)
        compose.setContent {
            NectarlinkTheme(Appearance(dynamicColor = false)) {
                CompositionLocalProvider(LocalReducedMotion provides true) { GamepadScreen(pc, scene.core, onClose = {}) }
            }
        }
        compose.waitForIdle()
    }

    private fun pad() = compose.onNodeWithContentDescription(app.getString(R.string.gamepad_title, "Studio PC"))

    /** Not with a touch: a finger may be on the pad meanwhile. */
    private fun customize() {
        compose.onNodeWithContentDescription(app.getString(R.string.gamepad_options, "Studio PC")).performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        compose.onNodeWithText(app.getString(R.string.desk_customize)).performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
    }

    private fun done() {
        compose.onNodeWithText(app.getString(R.string.action_done)).performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        scene.sent()
    }

    @Test
    fun `a controller that's plugged in stays, with nothing pressed`() {
        open()
        pad().performTouchInput {
            down(0, PadLayout(IntSize(width, height), density).faces.first { it.first == PadSnapshot.A }.second)
        }
        compose.waitForIdle()
        scene.sent()
        assertEquals(PadSnapshot(PadSnapshot.A), scene.pads.last().first)
        val unplugged = scene.unplugged
        customize()
        scene.sent()
        assertEquals(PadSnapshot(), scene.pads.last().first)
        for (second in 1..5) {
            val before = scene.pads.size
            compose.mainClock.advanceTimeBy(1_000)
            scene.sent()
            assertTrue("the PC hears of it in second $second", scene.pads.size > before)
            assertTrue(scene.pads.drop(before).all { it.first.isNeutral })
        }
        done()
        pad().assertExists()
        assertEquals("plugged in once", 1, scene.pads.count { it.second })
        assertEquals("and never out", unplugged, scene.unplugged)
    }

    @Test
    fun `without one plugged in, none is`() {
        scene.padAnswer = NectarlinkException.Denied()
        open()
        customize()
        scene.padAnswer = null
        compose.mainClock.advanceTimeBy(5_000)
        scene.sent()
        assertTrue(scene.pads.isEmpty())
        done()
        assertEquals("and it plays after", 1, scene.pads.count { it.second })
    }
}
