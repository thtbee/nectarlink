// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import app.nectarlink.android.elevated.HelperDoor
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class WindowLimitTest {
    private fun windows(pc: String, count: Int) = (1..count).map { pc to it.toUInt() }

    @Test
    fun aPcHasRoomForItsWindowsAndNoMore() {
        val open = windows("a", WindowLimit.PER_PC - 1)
        assertTrue(WindowLimit.allows(open, "a" to 99u))
        val full = windows("a", WindowLimit.PER_PC)
        assertFalse(WindowLimit.allows(full, "a" to 99u))
        assertTrue("another PC still has room", WindowLimit.allows(full, "b" to 1u))
    }

    @Test
    fun allPcsTogetherHaveALimitToo() {
        val open = windows("a", WindowLimit.PER_PC) + windows("b", WindowLimit.IN_ALL - WindowLimit.PER_PC)
        assertFalse(WindowLimit.allows(open, "c" to 1u))
    }

    @Test
    fun aWindowMayAlwaysReplaceItsOwn() {
        val full = windows("a", WindowLimit.PER_PC) + windows("b", WindowLimit.IN_ALL - WindowLimit.PER_PC)
        assertTrue(WindowLimit.allows(full, "a" to 1u))
    }

    @Test
    fun theHelperKeepsPlacesForEverythingElse() {
        // The control line, the phone's sound, and a short request.
        assertTrue(WindowLimit.IN_ALL + 3 <= HelperDoor.MAX_SERVED)
    }
}
