// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import android.view.InputDevice
import android.view.MotionEvent
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.WindowInfo
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** A stick held on an attached controller is let go when the app no longer hears of it. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class PhysicalGamepadBridgeTest {
    @get:Rule val compose = createComposeRule()

    private var focused by mutableStateOf(true)
    private var handler: PhysicalGamepadEventHandler? = null
    private var sent = PadSnapshot()

    private val host = object : PhysicalGamepadInputHost {
        override fun registerGamepadHandler(token: Any, handler: PhysicalGamepadEventHandler) {
            this@PhysicalGamepadBridgeTest.handler = handler
        }

        override fun unregisterGamepadHandler(token: Any) {
            handler = null
        }
    }
    private val window = object : WindowInfo {
        override val isWindowFocused: Boolean get() = focused
    }
    private val screen = object : LifecycleOwner {
        override val lifecycle = LifecycleRegistry(this)
    }

    private fun show() {
        compose.runOnUiThread { screen.lifecycle.currentState = Lifecycle.State.RESUMED }
        compose.setContent {
            CompositionLocalProvider(
                LocalPhysicalGamepadHost provides host,
                LocalWindowInfo provides window,
                LocalLifecycleOwner provides screen,
            ) {
                rememberPhysicalGamepadBridge(enabled = true) { next, _, _ -> sent = next }
            }
        }
        compose.waitForIdle()
    }

    private fun pushLeftStick() {
        val props = arrayOf(MotionEvent.PointerProperties().apply { id = 0 })
        val coords = arrayOf(MotionEvent.PointerCoords().apply { setAxisValue(MotionEvent.AXIS_X, 1f) })
        val event = MotionEvent.obtain(
            100L, 100L, MotionEvent.ACTION_MOVE, 1, props, coords, 0, 0, 1f, 1f, 7, 0, InputDevice.SOURCE_JOYSTICK, 0,
        )
        compose.runOnUiThread { handler!!.onGenericMotionEvent(event) }
        assertEquals(PadSnapshot(lx = 32767), sent)
    }

    @Test
    fun `another window in front, such as the notification shade, lets go of the stick`() {
        show()
        pushLeftStick()
        focused = false
        compose.waitForIdle()
        assertEquals(PadSnapshot(), sent)
        // Back in the game, the stick's next move counts as before.
        focused = true
        compose.waitForIdle()
        pushLeftStick()
    }

    @Test
    fun `the app going into the background lets go of the stick`() {
        show()
        pushLeftStick()
        compose.runOnUiThread { screen.lifecycle.currentState = Lifecycle.State.CREATED }
        compose.waitForIdle()
        assertEquals(PadSnapshot(), sent)
        assertEquals("no controller events are taken there", null, handler)
    }
}
