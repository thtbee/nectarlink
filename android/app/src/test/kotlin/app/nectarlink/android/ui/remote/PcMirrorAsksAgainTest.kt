// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.nectarlink.android.R
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.NectarlinkTheme
import app.nectarlink.core.Link
import app.nectarlink.core.NectarlinkException
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** When a phone that views a PC asks for its screen again by itself, and when somebody has to. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w393dp-h873dp-mdpi")
@ConscryptMode(ConscryptMode.Mode.OFF)
class PcMirrorAsksAgainTest {
    @get:Rule val compose = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private val scene = ControlPcScene(app)
    private val pc = ControlPcScene.pc()
    private val turning = StateRestorationTester(compose)
    private var there by mutableStateOf(true)
    private var source by mutableIntStateOf(0)
    private var frameRate by mutableIntStateOf(30)
    private val owner = object : LifecycleOwner {
        val registry = LifecycleRegistry(this).apply { currentState = Lifecycle.State.RESUMED }
        override val lifecycle: Lifecycle get() = registry
    }

    private fun open() {
        scene.running()
        scene.paired(pc)
        turning.setContent {
            NectarlinkTheme(Appearance(dynamicColor = false)) {
                CompositionLocalProvider(LocalReducedMotion provides true, LocalLifecycleOwner provides owner) {
                    if (there) {
                        PcMirrorView(pcId = pc.id, pcName = pc.name, core = scene.core, sourceSelectionTick = source, frameRate = frameRate)
                    }
                }
            }
        }
        compose.waitForIdle()
        assertEquals("opening it asks", 1, scene.screenAsks)
    }

    private fun loseConnection() {
        scene.paired(pc.copy(link = Link.Offline(lastSeen = null)))
        compose.waitForIdle()
        scene.paired(pc)
        compose.waitForIdle()
    }

    private fun turnPhone() {
        turning.emulateSavedInstanceStateRestore()
        compose.waitForIdle()
    }

    private fun leaveAndComeBack() {
        for (state in listOf(Lifecycle.State.CREATED, Lifecycle.State.RESUMED)) {
            compose.runOnIdle { owner.registry.currentState = state }
            compose.waitForIdle()
        }
    }

    private fun stopThere() {
        scene.core.pcScreenStopped(pc.id)
        compose.waitForIdle()
    }

    /** Everything that asks again by itself, where nothing holds; [asks] is how often it asked until now. */
    private fun staysAt(asks: Int) {
        loseConnection()
        turnPhone()
        leaveAndComeBack()
        frameRate = if (frameRate == 30) 60 else 30
        compose.waitForIdle()
        assertEquals("by itself", asks, scene.screenAsks)
    }

    /** Nothing but somebody here makes it ask again. */
    private fun waitsForSomebody(asks: Int) {
        staysAt(asks)
        compose.onNodeWithText(app.getString(R.string.action_try_again)).performClick()
        compose.waitForIdle()
        assertEquals("Try again", asks + 1, scene.screenAsks)
    }

    @Test
    fun `a lost connection comes back by itself`() {
        open()
        loseConnection()
        assertEquals(2, scene.screenAsks)
        turnPhone()
        assertEquals(3, scene.screenAsks)
    }

    @Test
    fun `a stop on the PC holds until Try again`() {
        open()
        stopThere()
        compose.onNodeWithText(app.getString(R.string.settings_elevated_state_stopped)).assertExists()
        waitsForSomebody(asks = 1)
        // It's asked for now: a lost connection is only that again.
        loseConnection()
        assertEquals(3, scene.screenAsks)
        stopThere()
        waitsForSomebody(asks = 3)
    }

    @Test
    fun `a stop while the connection was gone holds as well`() {
        for (code in listOf("STOPPED", "IN_USE")) {
            scene.screenAnswer = null
            val before = scene.screenAsks
            if (before == 0) open() else {
                source++
                compose.waitForIdle()
            }
            val asked = scene.screenAsks
            scene.screenAnswer = NectarlinkException.Internal("$code: not now")
            loseConnection()
            assertEquals("$code is an answer", asked + 1, scene.screenAsks)
            waitsForSomebody(asks = asked + 1)
        }
    }

    @Test
    fun `a refusal holds`() {
        scene.screenAnswer = NectarlinkException.Denied()
        open()
        // The PC asks its user now: there's nothing to try again yet, and it isn't asked twice.
        val waiting = compose.onNodeWithText(app.getString(R.string.see_screen_waiting, pc.name))
        val tryAgain = compose.onNodeWithText(app.getString(R.string.action_try_again))
        waiting.assertExists()
        tryAgain.assertDoesNotExist()
        staysAt(asks = 1)
        waiting.assertExists()
        tryAgain.assertDoesNotExist()

        scene.core.pcScreenRefused(pc.id)
        compose.waitForIdle()
        waiting.assertDoesNotExist()
        compose.onNodeWithText(app.getString(R.string.see_screen_paused)).assertExists()
        waitsForSomebody(asks = 1)
        waiting.assertExists()
    }

    @Test
    fun `any other failure doesn't`() {
        scene.screenAnswer = NectarlinkException.Timeout()
        open()
        loseConnection()
        assertEquals(2, scene.screenAsks)
    }

    @Test
    fun `opening the page anew, or another source, asks`() {
        open()
        stopThere()
        there = false
        compose.waitForIdle()
        there = true
        compose.waitForIdle()
        assertEquals("the page anew", 2, scene.screenAsks)
        stopThere()
        source++
        compose.waitForIdle()
        assertEquals("another source", 3, scene.screenAsks)
    }
}
