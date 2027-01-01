// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import android.content.res.Configuration
import android.view.InputDevice
import android.view.KeyEvent
import androidx.activity.OnBackPressedDispatcher
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.IntSize
import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.NectarlinkTheme
import app.nectarlink.core.Event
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

/** The Gamepad over the PC's picture from full screen to Leave: what the PC gets, with the real viewer and [ControlPcScene]'s PC. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w873dp-h393dp-land-mdpi")
@ConscryptMode(ConscryptMode.Mode.OFF)
class PcPadOverPictureTest {
    @get:Rule val compose = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private val scene = ControlPcScene(app)
    private lateinit var backs: OnBackPressedDispatcher
    private var upright by mutableStateOf(false)
    private var controller: PhysicalGamepadEventHandler? = null
    private val host = object : PhysicalGamepadInputHost {
        override fun registerGamepadHandler(token: Any, handler: PhysicalGamepadEventHandler) {
            controller = handler
        }

        override fun unregisterGamepadHandler(token: Any) {
            controller = null
        }
    }

    private fun fullScreen(device: Device = ControlPcScene.pc()) {
        open(device, RemoteMode.Screen)
        press(R.string.pc_mirror_fullscreen)
    }

    private fun open(device: Device, mode: RemoteMode) {
        scene.running()
        scene.paired(device)
        compose.setContent {
            backs = LocalOnBackPressedDispatcherOwner.current!!.onBackPressedDispatcher
            val turned = Configuration(LocalConfiguration.current).apply {
                if (upright) {
                    orientation = Configuration.ORIENTATION_PORTRAIT
                    screenWidthDp = 393
                    screenHeightDp = 873
                }
            }
            NectarlinkTheme(Appearance(dynamicColor = false)) {
                CompositionLocalProvider(
                    LocalReducedMotion provides true,
                    LocalConfiguration provides turned,
                    LocalPhysicalGamepadHost provides host,
                ) {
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
    }

    private fun button(id: Int, vararg args: Any): SemanticsNodeInteraction =
        compose.onNode(hasContentDescription(app.getString(id, *args)) and hasClickAction())

    /** Not with a touch: a finger may be on the pad meanwhile. */
    private fun press(id: Int, vararg args: Any) {
        button(id, *args).performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
    }

    private fun pad() = compose.onNodeWithContentDescription(app.getString(R.string.gamepad_title, "Studio PC"))

    /** The controller as the PC has it now. */
    private fun onPc(): PadSnapshot {
        compose.waitForIdle()
        scene.sent()
        return scene.pads.last().first
    }

    private fun holdA() {
        pad().performTouchInput {
            val layout = PadLayout(IntSize(width, height), density, overPicture = true)
            down(0, layout.faces.first { it.first == PadSnapshot.A }.second)
        }
        assertEquals(PadSnapshot(PadSnapshot.A), onPc())
    }

    private fun back() {
        compose.runOnUiThread { backs.onBackPressed() }
        compose.waitForIdle()
    }

    @Test
    fun `picked at the top of any page it opens over the screen`() {
        upright = true
        open(ControlPcScene.pc(), RemoteMode.Touchpad)
        assertEquals(0, scene.screenAsks)
        press(R.string.gamepad_open)
        compose.onNodeWithText(app.getString(R.string.gamepad_over_screen)).performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        assertEquals("the PC is asked for its screen", 1, scene.screenAsks)
        // It asks Android to turn the phone.
        upright = false
        compose.waitForIdle()
        pad().assertExists()
        press(R.string.gamepad_options, "Studio PC")
        compose.onNodeWithText(app.getString(R.string.gamepad_leave)).performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        pad().assertDoesNotExist()
        button(R.string.pc_mirror_exit_fullscreen).assertExists()
    }

    @Test
    fun `it plugs in once and stays through the mouse, with everything let go`() {
        fullScreen()
        press(R.string.gamepad_open)
        assertEquals(listOf(PadSnapshot() to true), scene.pads.filter { it.second })
        button(R.string.pc_mirror_exit_fullscreen).assertDoesNotExist()
        holdA()
        press(R.string.pc_mirror_mode_mouse)
        assertEquals(PadSnapshot(), onPc())
        pad().assertDoesNotExist()
        press(R.string.gamepad_open)
        press(R.string.gamepad_options, "Studio PC")
        compose.onNodeWithText(app.getString(R.string.gamepad_leave)).assertExists()
        assertEquals("plugged in once", 1, scene.pads.count { it.second })
        assertEquals("and never out", 0, scene.unplugged)
        // Back closes the options, then asks for a second one, and leaves the gamepad but not full screen.
        back()
        compose.onNodeWithText(app.getString(R.string.gamepad_leave)).assertDoesNotExist()
        back()
        pad().assertExists()
        back()
        pad().assertDoesNotExist()
        button(R.string.pc_mirror_exit_fullscreen).assertExists()
        scene.sent()
        assertEquals(1, scene.unplugged)
    }

    @Test
    fun `typing for more than a minute doesn't unplug it`() {
        fullScreen()
        press(R.string.gamepad_open)
        holdA()
        press(R.string.pc_mirror_keyboard)
        assertEquals(PadSnapshot(), onPc())
        for (second in 1..70) {
            val before = scene.pads.size
            compose.mainClock.advanceTimeBy(1_000)
            scene.sent()
            assertTrue("the PC hears of it in second $second", scene.pads.size > before)
        }
        assertTrue(scene.pads.takeLast(70).all { it.first.isNeutral })
        assertEquals(0, scene.unplugged)
    }

    @Test
    fun `Windows' question lets go of everything`() {
        fullScreen()
        press(R.string.gamepad_open)
        holdA()
        scene.core.onEvent(Event.PcMirrorSecureScreen("pc", on = true, locked = false))
        compose.waitForIdle()
        scene.sent()
        assertEquals("the PC lets go as it's unplugged", 1, scene.unplugged)
        val before = scene.pads.size
        compose.mainClock.advanceTimeBy(1_000)
        scene.sent()
        assertEquals("nothing is sent", before, scene.pads.size)
        scene.core.onEvent(Event.PcMirrorSecureScreen("pc", on = false, locked = false))
        compose.waitForIdle()
        assertEquals("and it comes back by itself", PadSnapshot(), onPc())
        assertEquals(2, scene.pads.count { it.second })
    }

    private fun customize() {
        press(R.string.gamepad_options, "Studio PC")
        compose.onNodeWithText(app.getString(R.string.desk_customize)).performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
    }

    @Test
    fun `a controller that's plugged in stays while the pad is arranged, with nothing pressed`() {
        fullScreen()
        press(R.string.gamepad_open)
        holdA()
        customize()
        assertEquals(PadSnapshot(), onPc())
        for (second in 1..5) {
            val before = scene.pads.size
            compose.mainClock.advanceTimeBy(1_000)
            scene.sent()
            assertTrue("the PC hears of it in second $second", scene.pads.size > before)
            assertTrue(scene.pads.drop(before).all { it.first.isNeutral })
        }
        // Nothing changed: Back asks nothing, and the pad is there again.
        back()
        pad().assertExists()
        assertEquals("plugged in once", 1, scene.pads.count { it.second })
        assertEquals("and never out", 0, scene.unplugged)
    }

    @Test
    fun `without a controller plugged in, arranging the pad plugs none in`() {
        scene.padAnswer = NectarlinkException.Denied()
        fullScreen()
        press(R.string.gamepad_open)
        customize()
        scene.padAnswer = null
        compose.mainClock.advanceTimeBy(5_000)
        scene.sent()
        assertTrue(scene.pads.isEmpty())
        back()
        assertEquals("and it plays after", PadSnapshot(), onPc())
    }

    private fun controllerA(action: Int) {
        val event = KeyEvent(100L, 100L, action, KeyEvent.KEYCODE_BUTTON_A, 0, 0, 7, 0, 0, InputDevice.SOURCE_GAMEPAD)
        compose.runOnUiThread { assertTrue(controller!!.onKeyEvent(event)) }
    }

    @Test
    fun `a controller plays on when the phone is turned upright while the pad is arranged`() {
        fullScreen()
        press(R.string.gamepad_open)
        customize()
        controllerA(KeyEvent.ACTION_DOWN)
        assertEquals("nothing is pressed while it's arranged", PadSnapshot(), onPc())
        upright = true
        compose.waitForIdle()
        controllerA(KeyEvent.ACTION_UP)
        assertEquals(PadSnapshot(), onPc())
        controllerA(KeyEvent.ACTION_DOWN)
        assertEquals(PadSnapshot(PadSnapshot.A), onPc())
        // Sideways again the arranging goes on, and the PC lets go.
        upright = false
        assertEquals(PadSnapshot(), onPc())
        assertEquals("plugged in once", 1, scene.pads.count { it.second })
    }

    @Test
    fun `a PC that takes no controller has no Gamepad button`() {
        fullScreen(ControlPcScene.pc(features = listOf("input.remote"), os = "macos"))
        button(R.string.pc_mirror_exit_fullscreen).assertExists()
        button(R.string.gamepad_open).assertDoesNotExist()
    }
}
