// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SoundStartsTest {
    private val starts = SoundStarts()

    @Test
    fun `asking twice in a row starts one sound`() {
        val first = starts.begin()!!
        assertNull(starts.begin())
        assertTrue(starts.take(first))
        assertFalse("only once", starts.take(first))
        assertNotNull("it can start again later", starts.begin())
    }

    @Test
    fun `a start called off meanwhile never begins`() {
        val muted = starts.begin()!!
        starts.cancel()
        assertFalse(starts.waits(muted))
        // Turned on again right away: only this one.
        val again = starts.begin()!!
        assertFalse(starts.take(muted))
        assertTrue(starts.take(again))
    }

    @Test
    fun `a new mirroring's start takes the place of the last one's`() {
        val old = starts.begin()!!
        val new = starts.restart()
        assertFalse(starts.take(old))
        assertTrue(starts.waits(new))
        assertTrue(starts.take(new))
        assertEquals(new + 1, starts.begin())
    }
}
