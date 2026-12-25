// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Assist listens to window changes only around a PC's typing and taps (#1420). */
class AssistRestTest {
    private val rest = AssistRest(afterMs = 1_000)

    @Test
    fun itStartsListeningOnceAndRestsAfterTheLastUse() {
        assertFalse(rest.awake)
        assertTrue(rest.used(now = 100))
        assertFalse("listening already", rest.used(now = 600))
        assertEquals("counted from the last use", 500L, rest.restIn(now = 1_100, holding = false))
        assertTrue(rest.awake)
        assertNull(rest.restIn(now = 1_600, holding = false))
        assertFalse(rest.awake)
    }

    @Test
    fun theNextUseWakesItAgain() {
        rest.used(now = 0)
        assertNull(rest.restIn(now = 5_000, holding = false))
        assertTrue(rest.used(now = 6_000))
    }

    @Test
    fun aPasswordStillKeptHoldsItAwake() {
        rest.used(now = 0)
        assertEquals(1_000L, rest.restIn(now = 5_000, holding = true))
        assertTrue(rest.awake)
        assertNull(rest.restIn(now = 6_000, holding = false))
    }
}
