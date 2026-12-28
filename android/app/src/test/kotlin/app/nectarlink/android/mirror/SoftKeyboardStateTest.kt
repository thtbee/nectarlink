// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** On/off state machine for hiding the phone's soft keyboard while a PC types (#921). */
class SoftKeyboardStateTest {

    @Test
    fun `entering and leaving explicit PC typing hides and restores the keyboard`() {
        val state = SoftKeyboardState(idleTimeoutMs = 30_000L)
        assertTrue(state.isEnabled)
        assertEquals(SoftKeyboardState.Decision(hidden = false, idleDelayMs = null), state.onServiceConnected(nowMs = 0L))

        val entered = state.onKeyboardSession("pc-1", active = true, nowMs = 1_000L)
        assertEquals(SoftKeyboardState.Decision(hidden = true, idleDelayMs = 30_000L), entered)

        val left = state.onKeyboardSession("pc-1", active = false, nowMs = 5_000L)
        assertEquals(SoftKeyboardState.Decision(hidden = false, idleDelayMs = null), left)
    }

    @Test
    fun `typing input during mirroring hides the keyboard and refreshes the idle deadline`() {
        val state = SoftKeyboardState(idleTimeoutMs = 30_000L)
        state.onServiceConnected(nowMs = 0L)

        assertEquals(
            SoftKeyboardState.Decision(hidden = true, idleDelayMs = 30_000L),
            state.onTypingInput("pc-1", nowMs = 1_000L),
        )
        // Still hidden just before the deadline.
        assertEquals(
            SoftKeyboardState.Decision(hidden = true, idleDelayMs = 1L),
            state.evaluate(nowMs = 30_999L),
        )
        // Another keystroke pushes the deadline out by another 30 s.
        assertEquals(
            SoftKeyboardState.Decision(hidden = true, idleDelayMs = 30_000L),
            state.onTypingInput("pc-1", nowMs = 20_000L),
        )
        // The old deadline (31_000) no longer expires it; remaining delay is 19 s.
        assertEquals(
            SoftKeyboardState.Decision(hidden = true, idleDelayMs = 19_000L),
            state.onIdleTimeout(nowMs = 31_000L),
        )
        // Once the new deadline (50_000) arrives, the keyboard comes back.
        assertEquals(
            SoftKeyboardState.Decision(hidden = false, idleDelayMs = null),
            state.onIdleTimeout(nowMs = 50_000L),
        )
    }

    @Test
    fun `idle timeout restores the keyboard even if keyboard_off never arrives`() {
        val state = SoftKeyboardState(idleTimeoutMs = 30_000L)
        state.onServiceConnected(nowMs = 0L)
        state.onKeyboardSession("pc-1", active = true, nowMs = 1_000L)

        assertEquals(
            SoftKeyboardState.Decision(hidden = false, idleDelayMs = null),
            state.onIdleTimeout(nowMs = 31_000L),
        )
        // Typing again immediately hides it again.
        assertEquals(
            SoftKeyboardState.Decision(hidden = true, idleDelayMs = 30_000L),
            state.onTypingInput("pc-1", nowMs = 35_000L),
        )
    }

    @Test
    fun `session end and global reset restore the keyboard immediately`() {
        val state = SoftKeyboardState(idleTimeoutMs = 30_000L)
        state.onServiceConnected(nowMs = 0L)

        state.onTypingInput("pc-1", nowMs = 1_000L)
        assertEquals(
            SoftKeyboardState.Decision(hidden = false, idleDelayMs = null),
            state.onSessionEnded("pc-1", nowMs = 2_000L),
        )

        state.onTypingInput("pc-1", nowMs = 3_000L)
        state.onKeyboardSession("pc-2", active = true, nowMs = 4_000L)
        assertEquals(
            SoftKeyboardState.Decision(hidden = false, idleDelayMs = null),
            state.onReset(nowMs = 5_000L),
        )
    }

    @Test
    fun `multiple PCs keep the keyboard hidden until the last active one leaves or times out`() {
        val state = SoftKeyboardState(idleTimeoutMs = 30_000L)
        state.onServiceConnected(nowMs = 0L)

        state.onKeyboardSession("pc-1", active = true, nowMs = 0L) // expires at 30_000
        assertEquals(
            SoftKeyboardState.Decision(hidden = true, idleDelayMs = 30_000L),
            state.onTypingInput("pc-2", nowMs = 10_000L), // expires at 40_000
        )

        // pc-2 stops at 20_000; pc-1 still has 10 s left.
        assertEquals(
            SoftKeyboardState.Decision(hidden = true, idleDelayMs = 10_000L),
            state.onSessionEnded("pc-2", nowMs = 20_000L),
        )

        // pc-2 types again at 25_000 (expires at 55_000), then stops at 35_000 after pc-1 expired at 30_000.
        state.onTypingInput("pc-2", nowMs = 25_000L)
        assertEquals(
            SoftKeyboardState.Decision(hidden = false, idleDelayMs = null),
            state.onSessionEnded("pc-2", nowMs = 35_000L),
        )
    }

    @Test
    fun `service loss restores the keyboard and clears stale sessions before reconnect`() {
        val state = SoftKeyboardState(idleTimeoutMs = 30_000L)
        state.onServiceConnected(nowMs = 0L)
        state.onKeyboardSession("pc-1", active = true, nowMs = 1_000L)

        val lost = state.onServiceDisconnected(nowMs = 2_000L)
        assertFalse(state.isServiceConnected)
        assertEquals(SoftKeyboardState.Decision(hidden = false, idleDelayMs = null), lost)

        // Reconnecting later (after Banking Pause or re-enabling Assist) does not re-hide it.
        val reconnected = state.onServiceConnected(nowMs = 5_000L)
        assertTrue(state.isServiceConnected)
        assertEquals(SoftKeyboardState.Decision(hidden = false, idleDelayMs = null), reconnected)
    }

    @Test
    fun `respects Assist on demand by hiding once the service connects while typing is fresh`() {
        val state = SoftKeyboardState(idleTimeoutMs = 30_000L)

        // Typing starts while Assist on demand is still bringing InputService up.
        val beforeConnect = state.onKeyboardSession("pc-1", active = true, nowMs = 1_000L)
        assertEquals(SoftKeyboardState.Decision(hidden = false, idleDelayMs = null), beforeConnect)

        // Service connects 300 ms later: hides immediately for the remaining 29.7 s.
        val afterConnect = state.onServiceConnected(nowMs = 1_300L)
        assertEquals(SoftKeyboardState.Decision(hidden = true, idleDelayMs = 29_700L), afterConnect)
    }

    @Test
    fun `does not hide if service connects only after typing already timed out`() {
        val state = SoftKeyboardState(idleTimeoutMs = 30_000L)
        state.onKeyboardSession("pc-1", active = true, nowMs = 1_000L)

        val lateConnect = state.onServiceConnected(nowMs = 35_000L)
        assertEquals(SoftKeyboardState.Decision(hidden = false, idleDelayMs = null), lateConnect)
    }

    @Test
    fun `disabling the setting restores the keyboard immediately and prevents hiding`() {
        val state = SoftKeyboardState(idleTimeoutMs = 30_000L)
        state.onServiceConnected(nowMs = 0L)
        state.onKeyboardSession("pc-1", active = true, nowMs = 1_000L)

        assertEquals(
            SoftKeyboardState.Decision(hidden = false, idleDelayMs = null),
            state.setEnabled(false, nowMs = 2_000L),
        )
        assertFalse(state.isEnabled)
        assertEquals(
            SoftKeyboardState.Decision(hidden = false, idleDelayMs = null),
            state.onTypingInput("pc-1", nowMs = 3_000L),
        )

        // Re-enabling while the recent typing session is still fresh hides immediately.
        val reenabled = state.setEnabled(true, nowMs = 4_000L)
        assertTrue(state.isEnabled)
        assertEquals(SoftKeyboardState.Decision(hidden = true, idleDelayMs = 29_000L), reenabled)

        // Turning off, letting the deadline pass, and turning back on stays unhidden.
        state.setEnabled(false, nowMs = 5_000L)
        val afterExpiry = state.setEnabled(true, nowMs = 40_000L)
        assertFalse(afterExpiry.hidden)
        assertNull(afterExpiry.idleDelayMs)
    }

    private val shown = SoftKeyboardState.Decision(hidden = false, idleDelayMs = null)

    /** A phone with Assist on and the mouse of "pc-1" just come over, at 1_000. */
    private fun withMouseHere() = SoftKeyboardState(idleTimeoutMs = 30_000L, pointerIdleMs = 120_000L).apply {
        onServiceConnected(nowMs = 0L)
        assertEquals(SoftKeyboardState.Decision(hidden = true, idleDelayMs = 120_000L), onPointerEntered("pc-1", nowMs = 1_000L))
    }

    @Test
    fun `the mouse coming over hides the keyboard before any key and its leaving brings it back`() {
        val state = withMouseHere()
        assertEquals(shown, state.onSessionEnded("pc-1", nowMs = 2_000L))
        // A move that was still on its way hides nothing.
        assertFalse(state.onPointerMoved("pc-1", arrived = true, nowMs = 2_001L))
        assertEquals(shown, state.evaluate(nowMs = 2_001L))
    }

    @Test
    fun `leaving after typing with the mouse here leaves nothing of the typing behind`() {
        val state = withMouseHere()
        state.onTypingInput("pc-1", nowMs = 2_000L)
        assertEquals(shown, state.onSessionEnded("pc-1", nowMs = 3_000L))
    }

    @Test
    fun `moves and keys keep it hidden and a mouse left alone gives it back until it moves`() {
        val state = withMouseHere()
        // Only pushes the deadline out: nothing to apply for each of hundreds of moves.
        assertFalse(state.onPointerMoved("pc-1", arrived = true, nowMs = 100_000L))
        assertEquals(SoftKeyboardState.Decision(hidden = true, idleDelayMs = 99_000L), state.onIdleTimeout(nowMs = 121_000L))
        // Typing says someone is at the PC too, past the 30 s of typing alone.
        state.onTypingInput("pc-1", nowMs = 200_000L)
        assertTrue(state.onIdleTimeout(nowMs = 319_999L).hidden)
        assertEquals(shown, state.onIdleTimeout(nowMs = 320_000L))

        assertTrue(state.onPointerMoved("pc-1", arrived = true, nowMs = 400_000L))
        assertTrue(state.evaluate(nowMs = 400_000L).hidden)
    }

    @Test
    fun `a move without its mouse here hides nothing`() {
        val state = SoftKeyboardState()
        state.onServiceConnected(nowMs = 0L)
        assertFalse(state.onPointerMoved("pc-1", arrived = true, nowMs = 1_000L))
        assertEquals(shown, state.evaluate(nowMs = 1_000L))
    }

    @Test
    fun `moves the phone has no pointer for bring it back`() {
        val state = withMouseHere()
        assertTrue(state.onPointerMoved("pc-1", arrived = false, nowMs = 2_000L))
        assertEquals(shown, state.evaluate(nowMs = 2_000L))
        assertFalse("told once", state.onPointerMoved("pc-1", arrived = false, nowMs = 2_001L))
        // Elevated is back and the mouse still here.
        assertTrue(state.onPointerMoved("pc-1", arrived = true, nowMs = 3_000L))
        assertTrue(state.evaluate(nowMs = 3_000L).hidden)
    }

    @Test
    fun `screen off, Assist off and the setting bring it back with the mouse still here`() {
        val screenOff = withMouseHere()
        assertEquals(shown, screenOff.onReset(nowMs = 2_000L))
        assertEquals("the screen on again, the mouse at rest", shown, screenOff.evaluate(nowMs = 3_000L))
        assertTrue(screenOff.onPointerMoved("pc-1", arrived = true, nowMs = 4_000L))
        assertTrue(screenOff.evaluate(nowMs = 4_000L).hidden)

        val assistOff = withMouseHere()
        assertEquals(shown, assistOff.onServiceDisconnected(nowMs = 2_000L))
        assertEquals(shown, assistOff.onServiceConnected(nowMs = 3_000L))
        assertTrue(assistOff.onPointerMoved("pc-1", arrived = true, nowMs = 4_000L))
        assertTrue(assistOff.evaluate(nowMs = 4_000L).hidden)

        val switchedOff = withMouseHere()
        assertEquals(shown, switchedOff.setEnabled(false, nowMs = 2_000L))
        switchedOff.onPointerMoved("pc-1", arrived = true, nowMs = 3_000L)
        assertEquals(shown, switchedOff.evaluate(nowMs = 3_000L))
    }

    @Test
    fun `Assist on demand hides it as soon as it connects after the mouse came over`() {
        val state = SoftKeyboardState(pointerIdleMs = 120_000L)
        assertEquals(shown, state.onPointerEntered("pc-1", nowMs = 1_000L))
        assertEquals(SoftKeyboardState.Decision(hidden = true, idleDelayMs = 119_000L), state.onServiceConnected(nowMs = 2_000L))
    }

    @Test
    fun `a mirror window closing ends the typing but not the mouse being here`() {
        val state = withMouseHere()
        state.onTypingInput("pc-1", nowMs = 2_000L)
        assertTrue(state.onKeyboardSession("pc-1", active = false, nowMs = 3_000L).hidden)
        assertEquals(shown, state.onSessionEnded("pc-1", nowMs = 4_000L))
    }

    @Test
    fun `one PC leaving doesn't show it under another PC's mouse`() {
        val state = withMouseHere()
        state.onPointerEntered("pc-2", nowMs = 2_000L)
        assertTrue(state.onSessionEnded("pc-1", nowMs = 3_000L).hidden)
        assertEquals(shown, state.onSessionEnded("pc-2", nowMs = 4_000L))
    }

    @Test
    fun `only text editing keys count as typing input`() {
        for (key in listOf("enter", "backspace", "delete", "left", "right", "up", "down", "tab", "copy", "cut", "select_all", "send")) {
            assertTrue("expected $key to count as typing", SoftKeyboardState.isTypingKey(key))
        }
        for (key in listOf("back", "home", "recents", "notifications", "lock", "keyboard_on", "keyboard_off", "unknown")) {
            assertFalse("expected $key not to count as typing", SoftKeyboardState.isTypingKey(key))
        }
    }
}
