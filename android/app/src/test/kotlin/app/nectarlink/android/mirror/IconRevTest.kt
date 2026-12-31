// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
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

    /** An icon called [name], as drawn at each size; nothing shows at a size in [blank]. */
    private fun drawing(name: String, vararg blank: Int): (Int) -> ByteArray? =
        { size -> if (size in blank) null else "$name at $size".toByteArray() }

    @Test
    fun aSharperIconIsTheOneThatWasListed() {
        val rev = iconRevHex("chat at 64".toByteArray())
        assertArrayEquals("chat at 96".toByteArray(), sharpIcon(rev, 96, drawing("chat")))
        // After an update the listed version's icon is gone, and Android draws its own.
        assertNull(sharpIcon(rev, 96, drawing("android")))
        assertNull(sharpIcon(rev, 96) { null })
        assertNull(sharpIcon(rev, 96) { error("no such file") })
        assertNull(sharpIcon(rev, 96, drawing("chat", 96)))
    }

    @Test
    fun anIconTheListCouldOnlyDrawSmallerHasASharperOneToo() {
        val rev = iconRevHex("chat at 48".toByteArray())
        assertArrayEquals("chat at 96".toByteArray(), sharpIcon(rev, 96, drawing("chat", 64)))
    }
}
