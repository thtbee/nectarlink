// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class KeyframeAsksTest {
    @Test
    fun `the first ask goes straight to the encoder`() {
        assertTrue(KeyframeAsks().take(0L))
        assertTrue(KeyframeAsks().take(123_456L))
    }

    @Test
    fun `a flood of asks reaches the encoder twice a second at most`() {
        val asks = KeyframeAsks()
        // A dropped stretch at 60 fps: every frame for 2 s asks again.
        val passed = (0 until 120).count { frame -> asks.take(frame * 1_000L / 60) }
        assertEquals(4, passed)
    }

    @Test
    fun `an ask after the interval goes through`() {
        val asks = KeyframeAsks()
        assertTrue(asks.take(10_000L))
        assertFalse(asks.take(10_499L))
        assertTrue(asks.take(10_500L))
        assertFalse(asks.take(10_600L))
    }
}
