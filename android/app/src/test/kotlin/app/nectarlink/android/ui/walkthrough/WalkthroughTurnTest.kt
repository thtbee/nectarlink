// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.walkthrough

import android.app.Application
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.PairingState
import app.nectarlink.android.ui.pairing.PairingActions
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

/** Turning the phone in setup keeps the card on show, wherever the picture goes. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w900dp-h900dp")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class WalkthroughTurnTest {

    @get:Rule
    val compose = createComposeRule()

    @Test
    fun turningKeepsTheCardOnShow() {
        val upright = DpSize(411.dp, 891.dp)
        var window by mutableStateOf(upright)
        compose.setContent {
            MaterialTheme {
                Box(Modifier.requiredSize(window)) {
                    WalkthroughScreen(
                        state = CoreState(),
                        step = WalkthroughStep.Permissions,
                        pairingActions = PAIRING,
                        onStepChange = {},
                        onSkip = {},
                        onFinishToHome = {},
                        onOpenFeaturesGuide = {},
                        onAccessChanged = {},
                    )
                }
            }
        }
        compose.onNodeWithContentDescription("Calls, Not allowed").performClick().assertIsSelected()
        // Sideways the picture is beside the step, in a small window it's gone.
        for (size in listOf(DpSize(891.dp, 411.dp), DpSize(411.dp, 430.dp), upright)) {
            window = size
            compose.waitForIdle()
            compose.onNodeWithContentDescription("Calls, Not allowed").assertIsSelected()
        }
    }

    /** The PC's code scanned with the camera right after installing: setup is still at its first page. */
    @Test
    fun aPairingFromOutsideShowsItsCodeAndThenWhatItPassedOver() {
        var state by mutableStateOf(CoreState())
        var step by mutableStateOf(WalkthroughStep.Welcome)
        compose.setContent {
            MaterialTheme {
                WalkthroughScreen(
                    state = state,
                    step = step,
                    pairingActions = PAIRING,
                    onStepChange = { step = it },
                    onSkip = {},
                    onFinishToHome = {},
                    onOpenFeaturesGuide = {},
                    onAccessChanged = {},
                )
            }
        }
        compose.waitForIdle()
        assertEquals(WalkthroughStep.Welcome, step)

        state = state.copy(pairing = PairingState.Joining)
        compose.waitForIdle()
        assertEquals(WalkthroughStep.Pair, step)

        state = state.copy(pairing = PairingState.Paired("Bee"))
        compose.waitForIdle()
        assertEquals("it says so first", WalkthroughStep.Pair, step)
        compose.onAllNodesWithText("Continue").onFirst().performClick()
        compose.waitForIdle()
        assertEquals(WalkthroughStep.Permissions, step)
    }

    /** Paired later: the PC's code is scanned with the camera once setup is at its last page. */
    @Test
    fun aPairingAfterThePairStepShowsItsCodeToo() {
        var state by mutableStateOf(CoreState())
        var step by mutableStateOf(WalkthroughStep.Done)
        compose.setContent {
            MaterialTheme {
                WalkthroughScreen(
                    state = state,
                    step = step,
                    pairingActions = PAIRING,
                    onStepChange = { step = it },
                    onSkip = {},
                    onFinishToHome = {},
                    onOpenFeaturesGuide = {},
                    onAccessChanged = {},
                )
            }
        }
        compose.waitForIdle()
        assertEquals(WalkthroughStep.Done, step)

        state = state.copy(pairing = PairingState.Joining)
        compose.waitForIdle()
        assertEquals(WalkthroughStep.Pair, step)

        state = state.copy(pairing = PairingState.Paired("Bee"))
        compose.waitForIdle()
        compose.onAllNodesWithText("Continue").onFirst().performClick()
        compose.waitForIdle()
        assertEquals("the permissions were seen already", WalkthroughStep.PowerLevel, step)
    }

    /** Paired, and the phone locked without tapping Continue. */
    @Test
    fun thePairStepLooksForPcsOnlyWhileItShows() {
        val screen = object : LifecycleOwner {
            override val lifecycle = LifecycleRegistry(this)
        }
        val looking = mutableListOf<Boolean>()
        val actions = object : PairingActions by PAIRING {
            override fun visible(open: Boolean) {
                looking += open
            }
        }
        var step by mutableStateOf(WalkthroughStep.Pair)
        compose.runOnUiThread { screen.lifecycle.currentState = Lifecycle.State.RESUMED }
        compose.setContent {
            CompositionLocalProvider(LocalLifecycleOwner provides screen) {
                MaterialTheme {
                    WalkthroughScreen(
                        state = CoreState(pairing = PairingState.Paired("Bee")),
                        step = step,
                        pairingActions = actions,
                        onStepChange = { step = it },
                        onSkip = {},
                        onFinishToHome = {},
                        onOpenFeaturesGuide = {},
                        onAccessChanged = {},
                    )
                }
            }
        }
        compose.waitForIdle()
        assertEquals(listOf(true), looking)

        compose.runOnUiThread { screen.lifecycle.currentState = Lifecycle.State.CREATED }
        compose.waitForIdle()
        assertEquals("the screen went off", listOf(true, false), looking)

        compose.runOnUiThread { screen.lifecycle.currentState = Lifecycle.State.RESUMED }
        compose.waitForIdle()
        assertEquals(listOf(true, false, true), looking)

        step = WalkthroughStep.PowerLevel
        compose.waitForIdle()
        assertEquals("the step was left", listOf(true, false, true, false), looking)
    }
}

private val PAIRING = object : PairingActions {
    override fun visible(open: Boolean) = Unit
    override fun join(link: String) = Unit
    override fun pairNearby(id: String) = Unit
    override fun confirm(matches: Boolean) = Unit
    override fun compareAsk() = Unit
    override fun ignoreAsk() = Unit
    override fun reset() = Unit
    override fun tryAgain() = Unit
    override fun unreached() = null
    override suspend fun showCode(): String? = null
}
