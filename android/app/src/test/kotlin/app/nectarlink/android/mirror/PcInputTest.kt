// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import app.nectarlink.android.mirror.PcInput.Verdict
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.TouchPhase
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** When a PC's taps and keys reach this phone's own screen. */
class PcInputTest {
    private val tap = MirrorInputEvent.Touch(TouchPhase.DOWN, 0.5f, 0.5f, 0u.toUByte())
    private val lift = MirrorInputEvent.Touch(TouchPhase.UP, 0.5f, 0.5f, 0u.toUByte())
    private val scroll = MirrorInputEvent.Scroll(0.5f, 0.5f, 0f, 1f)
    private val text = MirrorInputEvent.Text("hello")
    private fun key(name: String) = MirrorInputEvent.Key(name)

    private fun verdict(
        input: MirrorInputEvent,
        shared: Boolean = false,
        pointer: Boolean = false,
        typing: Boolean = false,
        ownScreen: Boolean = false,
        hasAdb: Boolean = false,
        fingerDown: Boolean = false,
    ) = PcInput.verdict(input, shared, pointer, typing, ownScreen, hasAdb, fingerDown)

    @Test
    fun nothingIsTakenWhileNothingIsShared() {
        for (input in listOf(tap, scroll, text, key("enter"), key("notifications"), key("home"))) {
            assertEquals("$input", Verdict.NOT_SHARED, verdict(input))
        }
        // How a PC says it starts typing: "Typing from" shows with it.
        assertEquals(Verdict.TAKE, verdict(key("keyboard_on")))
    }

    @Test
    fun aPcThatHasToAskControlsNothingUntilTheScreenIsShared() {
        assertFalse(PcInput.mayControl(asks = true, shared = false))
        assertTrue(PcInput.mayControl(asks = true, shared = true))
        assertTrue(PcInput.mayControl(asks = false, shared = false))
    }

    @Test
    fun aPcCanAlwaysLockThePhone() {
        assertEquals(Verdict.TAKE, verdict(key("lock")))
        assertEquals(Verdict.TAKE, verdict(key("lock"), ownScreen = true))
        assertFalse("it presses nothing", PcInput.presses(key("lock")))
    }

    @Test
    fun onlyThePcWhoseMouseIsHereTakesItAway() {
        PcInput.pointerEntered("a")
        assertTrue(PcInput.pointerFromAnother("b"))
        assertFalse(PcInput.pointerFromAnother("a"))
        assertFalse(PcInput.pointerLeft("b"))
        assertTrue(PcInput.pointerLeft("a"))
        assertFalse("once", PcInput.pointerLeft("a"))
        // Nobody's: a PC lost before its mouse was noted still takes it away.
        assertFalse(PcInput.pointerFromAnother("b"))
    }

    @Test
    fun aSharedScreenAndTheMouseOverHereTakeEverything() {
        for (input in listOf(tap, scroll, text, key("enter"), key("notifications"))) {
            assertEquals("$input", Verdict.TAKE, verdict(input, shared = true))
            assertEquals("$input", Verdict.TAKE, verdict(input, pointer = true))
        }
    }

    @Test
    fun typingTakesTextAndItsKeysOnly() {
        for (input in listOf(text, key("enter"), key("backspace"), key("back"), key("home"))) {
            assertEquals("$input", Verdict.TAKE, verdict(input, typing = true))
        }
        for (input in listOf(tap, scroll, key("notifications"), key("recents"))) {
            assertEquals("$input", Verdict.NOT_SHARED, verdict(input, typing = true))
        }
    }

    @Test
    fun nectarlinksOwnScreensCanOnlyBeLeft() {
        for (input in listOf(tap, scroll, text, key("enter"), key("tab"))) {
            assertEquals("$input", Verdict.OWN_SCREEN, verdict(input, shared = true, ownScreen = true))
        }
        for (name in listOf("back", "home", "recents", "lock")) {
            assertEquals(name, Verdict.TAKE, verdict(key(name), shared = true, ownScreen = true))
        }
    }

    @Test
    fun aPcWithUsbDebuggingAccessUsesNectarlinksOwnScreensToo() {
        for (input in listOf(tap, scroll, text, key("enter"), key("tab"), key("back"))) {
            assertEquals("$input", Verdict.TAKE, verdict(input, shared = true, ownScreen = true, hasAdb = true))
            assertEquals("$input", Verdict.TAKE, verdict(input, pointer = true, ownScreen = true, hasAdb = true))
            // It still has to be shown the screen, or have its mouse here.
            assertEquals("$input", Verdict.NOT_SHARED, verdict(input, ownScreen = true, hasAdb = true))
        }
        assertEquals("typing alone taps nothing", Verdict.NOT_SHARED, verdict(tap, typing = true, ownScreen = true, hasAdb = true))
    }

    @Test
    fun aFingerThatWentDownComesUpAgain() {
        assertEquals(Verdict.TAKE, verdict(lift, shared = true, ownScreen = true, fingerDown = true))
        assertEquals(Verdict.TAKE, verdict(lift, fingerDown = true))
        assertEquals(Verdict.NOT_SHARED, verdict(lift))
    }

    @Test
    fun aMouseMovesOnNectarlinksOwnScreensButPressesNothingThere() {
        fun mouse(buttons: Int = 0, dy: Float = 0f) = MirrorInputEvent.Mouse(0.5f, 0.5f, buttons.toUByte(), 0f, dy, false)
        assertEquals(Verdict.NOT_SHARED, verdict(mouse()))
        assertEquals(Verdict.NOT_SHARED, verdict(mouse(), typing = true))
        for (input in listOf(mouse(), mouse(1), mouse(2), mouse(dy = 1f))) assertEquals(Verdict.TAKE, verdict(input, shared = true))
        assertEquals(Verdict.TAKE, verdict(mouse(), shared = true, ownScreen = true))
        for (input in listOf(mouse(1), mouse(2), mouse(dy = 1f))) {
            assertEquals("$input", Verdict.OWN_SCREEN, verdict(input, shared = true, ownScreen = true))
            assertEquals("$input", Verdict.TAKE, verdict(input, shared = true, ownScreen = true, hasAdb = true))
        }
        // A button that went down comes up again, whatever changed.
        assertEquals(Verdict.TAKE, verdict(mouse(), fingerDown = true))
        assertTrue(PcInput.presses(mouse(4)))
        assertFalse(PcInput.presses(mouse(dy = 1f)))
    }

    @Test
    fun aControllerCanAlwaysBeLetGoOf() {
        fun pad(lx: Int = 0, rt: Int = 0) =
            MirrorInputEvent.Gamepad(0u.toUShort(), lx.toShort(), 0, 0, 0, 0u.toUByte(), rt.toUByte())
        assertEquals(Verdict.TAKE, verdict(pad()))
        assertEquals(Verdict.TAKE, verdict(pad(), shared = true, ownScreen = true))
        assertFalse(PcInput.presses(pad()))
        for (held in listOf(pad(lx = 9_000), pad(rt = 255))) {
            assertEquals(Verdict.NOT_SHARED, verdict(held))
            assertEquals(Verdict.OWN_SCREEN, verdict(held, shared = true, ownScreen = true))
            assertTrue(PcInput.presses(held))
        }
    }

    @Test
    fun anAnswerRightAfterAPcsTapIsThatTap() {
        assertFalse("no PC tapped yet", PcInput.isPcTap(0L, 500L))
        assertTrue(PcInput.isPcTap(10_000L, 10_300L))
        assertFalse(PcInput.isPcTap(10_000L, 10_000L + PcInput.PC_TAP_MS))
        assertTrue(PcInput.presses(tap) && PcInput.presses(key("enter")) && !PcInput.presses(key("home")))
    }
}
