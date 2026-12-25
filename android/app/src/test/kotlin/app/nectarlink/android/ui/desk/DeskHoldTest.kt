// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.desk

import android.app.Application
import androidx.compose.foundation.layout.Row
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performTouchInput
import app.nectarlink.android.R
import app.nectarlink.android.ui.theme.AppFonts
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

/** Lock PC on the Desk clock keeps the tray up only while it's held, also when it goes away under the finger. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class DeskHoldTest {
    @get:Rule
    val compose = createComposeRule()

    private var shown by mutableStateOf(true)
    private val holds = mutableListOf<Boolean>()

    private fun show() = compose.setContent {
        val fonts = AppFonts(RuntimeEnvironment.getApplication().assets)
        CompositionLocalProvider(LocalDeskLook provides DeskLook(graphite = false, fonts = fonts, warning = Color.Red)) {
            Row { if (shown) HoldToLock(onLock = {}, onLocked = {}, onHolding = { holds += it }) }
        }
    }

    private fun tile() =
        compose.onNodeWithContentDescription(RuntimeEnvironment.getApplication().getString(R.string.action_lock_pc))

    @Test
    fun aHoldEndsWhenTheTileLeavesUnderTheFinger() {
        show()
        tile().performTouchInput { down(center) }
        compose.runOnIdle { assertEquals(true, holds.last()) }
        shown = false
        compose.runOnIdle { assertEquals(false, holds.last()) }
    }

    @Test
    fun aHoldEndsWithTheFinger() {
        show()
        tile().performTouchInput { down(center) }
        tile().performTouchInput { up() }
        compose.runOnIdle { assertEquals(listOf(true, false), holds) }
    }
}
