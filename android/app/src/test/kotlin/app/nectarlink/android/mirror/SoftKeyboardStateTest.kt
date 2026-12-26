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
