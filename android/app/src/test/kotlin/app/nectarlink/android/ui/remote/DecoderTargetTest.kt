// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DecoderTargetTest {
    @Test
    fun destructionWaitsForCodecAndRejectsQueuedDecoder() {
        val released = mutableListOf<String>()
        val target = DecoderTarget("surface") { released += it }
        assertTrue(target.begin())
        target.retire { released += "texture" }
        assertTrue(released.isEmpty())
        target.end()
        assertFalse(target.begin())
        assertEquals(listOf("surface", "texture"), released)
    }

    @Test
    fun idleSurfaceCanRestartUntilDestroyed() {
        var releases = 0
        val target = DecoderTarget(Unit) { releases++ }
        repeat(2) {
            assertTrue(target.begin())
            target.end()
        }
        assertEquals(0, releases)
        target.retire()
        assertEquals(1, releases)
        assertFalse(target.begin())
    }
}
