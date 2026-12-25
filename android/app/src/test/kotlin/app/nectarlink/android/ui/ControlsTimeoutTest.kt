// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ControlsTimeoutTest {
    @Test
    fun `controls stay up under a screen reader and longer for who asked for more time`() {
        assertNull(controlsTimeout(3_000, exploring = true, recommendedMs = 3_000))
        assertEquals(3_000L, controlsTimeout(3_000, exploring = false, recommendedMs = 3_000))
        assertEquals(30_000L, controlsTimeout(3_000, exploring = false, recommendedMs = 30_000))
        // Before Android 10 there's nothing to ask.
        assertEquals(6_000L, controlsTimeout(6_000, exploring = false, recommendedMs = 0))
    }
}
