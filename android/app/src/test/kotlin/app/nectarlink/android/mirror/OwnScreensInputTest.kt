// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Activity
import android.app.Application
import android.os.Looper
import app.nectarlink.android.elevated.DeviceControl
import app.nectarlink.core.DeviceInput
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.TouchPhase
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import java.time.Duration

/** Input from another device doesn't reach NectarLink's own screens, also when one comes up halfway. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class OwnScreensInputTest {
    private val app = RuntimeEnvironment.getApplication()
    private val instance = InputService::class.java.getDeclaredField("instance").apply { isAccessible = true }
    private val service = Robolectric.buildService(InputService::class.java).get()
    private val own = Robolectric.buildActivity(Activity::class.java).setup().get()

    @Before
    fun aPcTouchesThePhoneThroughAssist() {
        instance.set(null, service)
        PcInput.pointerEntered("pc")
    }

    @After
    fun itLeaves() {
        PcInput.Screens.onActivityPaused(own)
        PcInput.pointerLeft("pc")
        PcInput.liftFingers()
        pass(1_000)
        instance.set(null, null)
        // The next test's clock starts over: this one's last tap would look recent to it.
        PcInput::class.java.getDeclaredField("lastTapMs").apply { isAccessible = true }.setLong(PcInput, 0L)
    }

    private fun pass(ms: Long) = shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(ms))

    private fun touch(action: TouchPhase, y: Float = 0.5f): Boolean {
        val input = MirrorInputEvent.Touch(action, 0.5f, y, 0u.toUByte())
        return PcInput.takes(app, "pc", input, typing = false).also {
            if (it) InputService.handle(input)
            shadowOf(Looper.getMainLooper()).idle()
        }
    }

    private fun gestures() = shadowOf(service).gesturesDispatched.size

    @Test
    fun aTapOnAnotherAppIsPlayed() {
        assertTrue(touch(TouchPhase.DOWN) && touch(TouchPhase.UP))
        assertEquals(1, gestures())
    }

    @Test
    fun aTapBegunBeforeOurScreenCameIsntPlayedOnIt() {
        touch(TouchPhase.DOWN)
        PcInput.Screens.onActivityResumed(own)
        touch(TouchPhase.UP)
        pass(2_000)
        assertEquals(0, gestures())
        // Nor once that screen is gone again.
        PcInput.Screens.onActivityPaused(own)
        pass(2_000)
        assertEquals(0, gestures())
    }

    @Test
    fun aFingerLiftedOnlyAfterOurScreenLeftIsntPlayedEither() {
        touch(TouchPhase.DOWN)
        PcInput.Screens.onActivityResumed(own)
        shadowOf(Looper.getMainLooper()).idle()
        PcInput.Screens.onActivityPaused(own)
        touch(TouchPhase.UP)
        assertEquals(0, gestures())
    }

    @Test
    fun aLongPressBegunBeforeIsntPlayedOnIt() {
        touch(TouchPhase.DOWN)
        pass(InputService.LONG_PRESS_MS - 50)
        PcInput.Screens.onActivityResumed(own)
        pass(2_000)
        assertEquals(0, gestures())
    }

    @Test
    fun aDragAndTheWheelStopToo() {
        touch(TouchPhase.DOWN)
        touch(TouchPhase.MOVE, y = 0.3f)
        val wheel = MirrorInputEvent.Scroll(0.5f, 0.5f, 0f, 1f, false)
        assertTrue(PcInput.takes(app, "pc", wheel, typing = false))
        InputService.handle(wheel)
        PcInput.Screens.onActivityResumed(own)
        touch(TouchPhase.UP, y = 0.3f)
        pass(2_000)
        assertEquals(0, gestures())
    }

    /** Text waits its turn on the main thread, and one of our screens can come up meanwhile. */
    @Test
    fun textStillWaitingIsntTypedThere() {
        val typed = mutableListOf<String>()
        InputService.typeOr("before") { typed.add(it) }
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals(listOf("before"), typed)
        InputService.typeOr("after") { typed.add(it) }
        PcInput.Screens.onActivityResumed(own)
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals(listOf("before"), typed)
    }

    @Test
    fun anotherPhonesTouchpadPressesNothingThere() {
        val presses = listOf(
            DeviceInput.Button("left", "click"),
            DeviceInput.Button("left", "down"),
            DeviceInput.Key("enter", emptyList()),
            DeviceInput.Key("win", listOf("ctrl")),
            DeviceInput.Text("123456"),
        )
        presses.forEach { assertTrue("$it elsewhere", PcInput.takesFromTouchpad(app, it)) }
        PcInput.Screens.onActivityResumed(own)
        presses.forEach { assertFalse("$it here", PcInput.takesFromTouchpad(app, it)) }
        // Moving about, letting go and leaving still work.
        listOf(
            DeviceInput.Move(4f, 2f),
            DeviceInput.Scroll(0f, 1f),
            DeviceInput.Button("left", "up"),
            DeviceInput.Key("win", emptyList()),
        ).forEach { assertTrue("$it here", PcInput.takesFromTouchpad(app, it)) }
    }

    /** Without Elevated a click comes back undone; on our screens it isn't even tried. */
    @Test
    fun theTouchpadsWayInAsksFirst() {
        val click = DeviceInput.Button("left", "click")
        assertFalse(DeviceControl.handle(app, click))
        PcInput.Screens.onActivityResumed(own)
        assertTrue(DeviceControl.handle(app, click))
    }
}
