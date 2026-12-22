// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.walkthrough

import android.app.Application
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.ui.pairing.PairingActions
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
