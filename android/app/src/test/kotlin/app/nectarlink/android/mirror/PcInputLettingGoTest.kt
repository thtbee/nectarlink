// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Application
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.TouchPhase
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadows.ShadowSystemClock
import java.time.Duration

/** Android clicks as a button or finger comes up: an answer right after that is the PC's, however long it was held. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class PcInputLettingGoTest {
    private val app = RuntimeEnvironment.getApplication()

    @Before
    fun theMouseIsHere() {
        // Further on than any test before this one: the last tap stays in memory.
        hours++
        pass(hours * 3_600_000L)
        PcInput.pointerEntered("pc")
        assertFalse(PcInput.answeredByPc(app))
    }

    @After
    fun itLeaves() {
        PcInput.pointerLeft("pc")
        PcInput.liftFingers()
        PcInput.stopPointer()
    }

    private fun pass(ms: Long) = ShadowSystemClock.advanceBy(Duration.ofMillis(ms))

    private fun holdLong() {
        pass(PcInput.PC_TAP_MS + 100L)
        assertFalse("the press itself is long ago", PcInput.answeredByPc(app))
    }

    private fun touch(action: TouchPhase) = MirrorInputEvent.Touch(action, 0.5f, 0.5f, 0u.toUByte())

    private fun pad(buttons: Int) = MirrorInputEvent.Gamepad(buttons.toUShort(), 0, 0, 0, 0, 0u.toUByte(), 0u.toUByte())

    @Test
    fun aMouseButtonHeldLongCountsAsItIsLetGo() {
        assertEquals(1, PcInput.buttons(app, "pc", 1))
        holdLong()
        assertEquals(0, PcInput.buttons(app, "pc", 0))
        assertTrue(PcInput.answeredByPc(app))
        pass(PcInput.PC_TAP_MS)
        // Only moving on afterwards presses nothing.
        assertEquals(0, PcInput.buttons(app, "pc", 0))
        assertFalse(PcInput.answeredByPc(app))
    }

    @Test
    fun oneOfTwoButtonsLetGoCountsToo() {
        PcInput.buttons(app, "pc", 3)
        holdLong()
        assertEquals(2, PcInput.buttons(app, "pc", 2))
        assertTrue(PcInput.answeredByPc(app))
    }

    @Test
    fun aMouseThatLeavesWithAButtonDownLetsItGo() {
        PcInput.buttons(app, "pc", 1)
        holdLong()
        PcInput.stopPointer()
        assertTrue(PcInput.answeredByPc(app))
    }

    @Test
    fun aButtonHeldInTheMirrorCountsAsItComesUpOrIsLifted() {
        fun mouse(buttons: Int) = MirrorInputEvent.Mouse(0.5f, 0.5f, buttons.toUByte(), 0f, 0f, false)
        assertTrue(PcInput.takes(app, "pc", mouse(1), typing = false))
        holdLong()
        assertTrue(PcInput.takes(app, "pc", mouse(0), typing = false))
        assertTrue(PcInput.answeredByPc(app))
        pass(PcInput.PC_TAP_MS)
        // Hovering presses nothing.
        assertTrue(PcInput.takes(app, "pc", mouse(0), typing = false))
        assertFalse(PcInput.answeredByPc(app))

        assertTrue(PcInput.takes(app, "pc", mouse(2), typing = false))
        holdLong()
        PcInput.liftFingers()
        assertTrue(PcInput.answeredByPc(app))
    }

    @Test
    fun aFingerCountsAsItComesUpOrIsLifted() {
        assertTrue(PcInput.takes(app, "pc", touch(TouchPhase.DOWN), typing = false))
        holdLong()
        assertTrue(PcInput.takes(app, "pc", touch(TouchPhase.UP), typing = false))
        assertTrue(PcInput.answeredByPc(app))

        pass(PcInput.PC_TAP_MS)
        PcInput.takes(app, "pc", touch(TouchPhase.DOWN), typing = false)
        holdLong()
        PcInput.liftFingers()
        assertTrue("sharing ended with it down", PcInput.answeredByPc(app))

        pass(PcInput.PC_TAP_MS)
        PcInput.liftFingers()
        assertFalse("none was down", PcInput.answeredByPc(app))
    }

    @Test
    fun aControllersButtonCountsAsItIsLetGo() {
        assertTrue(PcInput.takes(app, "pc", pad(0x1000), typing = false))
        holdLong()
        assertTrue(PcInput.takes(app, "pc", pad(0), typing = false))
        assertTrue(PcInput.answeredByPc(app))
        pass(PcInput.PC_TAP_MS)
        PcInput.takes(app, "pc", pad(0), typing = false)
        assertFalse("at rest it presses nothing", PcInput.answeredByPc(app))
    }

    private companion object {
        var hours = 0L
    }
}
