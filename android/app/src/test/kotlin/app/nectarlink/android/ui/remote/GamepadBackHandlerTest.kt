// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import androidx.activity.OnBackPressedDispatcher
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.v2.createComposeRule
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** Back with a controller whose Back button Android keeps: first the game's, then the screen's. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class GamepadBackHandlerTest {
    @get:Rule val compose = createComposeRule()

    private var playing by mutableStateOf(true)
    private var toGame = 0
    private var closed = 0
    private lateinit var backs: OnBackPressedDispatcher

    private fun show(backIsAndroids: Boolean = true, alwaysTwice: Boolean = false) {
        val gamepad = PhysicalGamepadBridgeState(
            connectedDevices = listOf(ConnectedGamepad(id = 7, name = "Pad", backIsAndroids = backIsAndroids)),
            snapshot = PadSnapshot(),
            lastActivityMs = 0L,
            tapBack = { toGame++ },
        )
        compose.setContent {
            backs = LocalOnBackPressedDispatcherOwner.current!!.onBackPressedDispatcher
            BackHandler { closed++ }
            GamepadBackHandler(gamepad, playing, alwaysTwice)
        }
        compose.waitForIdle()
    }

    private fun back() {
        compose.runOnUiThread { backs.onBackPressed() }
        compose.waitForIdle()
    }

    @Test
    fun `the first Back goes to the game and a second right after leaves`() {
        show()
        back()
        assertEquals(1 to 0, toGame to closed)
        back()
        assertEquals(1 to 1, toGame to closed)
    }

    @Test
    fun `a Back some time later goes to the game again`() {
        show()
        back()
        compose.mainClock.advanceTimeBy(BACK_AGAIN_MS + 100)
        compose.waitForIdle()
        back()
        assertEquals(2 to 0, toGame to closed)
    }

    @Test
    fun `with other controllers Back leaves at once`() {
        show(backIsAndroids = false)
        back()
        assertEquals(0 to 1, toGame to closed)
    }

    @Test
    fun `on the gamepad's own screen a single Back never leaves a game`() {
        show(backIsAndroids = false, alwaysTwice = true)
        back()
        assertEquals("nothing was pressed in the game either", 0 to 0, toGame to closed)
        back()
        assertEquals(0 to 1, toGame to closed)
    }

    @Test
    fun `while the PC doesn't take the controller, Back leaves at once`() {
        playing = false
        show(alwaysTwice = true)
        back()
        assertEquals(0 to 1, toGame to closed)
    }
}
