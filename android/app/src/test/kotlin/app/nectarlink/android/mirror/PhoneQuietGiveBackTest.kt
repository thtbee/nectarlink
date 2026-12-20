// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.ConscryptMode

@RunWith(RobolectricTestRunner::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class PhoneQuietGiveBackTest {
    @Test
    fun `a volume put back is forgotten`() {
        var calls = 0
        assertTrue(PhoneQuiet.giveBack(0) { calls++ })
        assertEquals(1, calls)
    }

    @Test
    fun `a volume that couldn't go back is kept to try again`() {
        assertFalse(PhoneQuiet.giveBack(0) { throw SecurityException("not now") })
    }

    @Test
    fun `a volume the user turned up stays theirs`() {
        var calls = 0
        assertTrue(PhoneQuiet.giveBack(7) { calls++ })
        assertEquals(0, calls)
    }
}
