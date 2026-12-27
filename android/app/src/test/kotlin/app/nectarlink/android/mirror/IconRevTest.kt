// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class IconRevTest {
    @Test
    fun theRevisionIsTheStartOfTheSha256InLowercaseHex() {
        assertEquals("e3b0c44298fc1c14", iconRevHex(ByteArray(0)))
        assertEquals("ba7816bf8f01cfea", iconRevHex("abc".toByteArray()))
    }

    @Test
    fun theRevisionIsSixteenHexDigitsAndChangesWithTheIcon() {
        val icon = ByteArray(1_000) { it.toByte() }
        val rev = iconRevHex(icon)
        assertTrue(rev, rev.matches(Regex("[0-9a-f]{16}")))
        assertEquals(rev, iconRevHex(icon.copyOf()))
        assertNotEquals(rev, iconRevHex(icon.copyOf(999)))
    }
}
