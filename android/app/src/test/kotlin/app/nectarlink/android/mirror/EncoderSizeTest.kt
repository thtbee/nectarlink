// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class EncoderSizeTest {
    /** An encoder that takes up to [maxW] x [maxH], sides aligned to [align]. */
    private fun encoder(maxW: Int, maxH: Int, align: Int = 2) = EncoderSize.Limits(align, align) { w, h ->
        w in 96..maxW && h in 96..maxH && w % align == 0 && h % align == 0
    }

    /** An encoder limited by its picture area, in 16x16 blocks, either way up. */
    private fun blocks(max: Int) = EncoderSize.Limits(2, 2) { w, h ->
        ((w + 15) / 16) * ((h + 15) / 16) <= max && maxOf(w, h) <= 4096
    }

    private fun shape(size: Pair<Int, Int>) = size.first.toDouble() / size.second

    @Test
    fun `a size the encoder takes stays as it is`() {
        assertEquals(1920 to 1200, EncoderSize.fit(1920, 1200, encoder(4096, 4096)))
        assertEquals(1080 to 2400, EncoderSize.fit(1080, 2400, blocks(36_864)))
    }

    @Test
    fun `without the encoder's limits the size goes as asked`() {
        assertEquals(1920 to 1200, EncoderSize.fit(1920, 1200, null))
    }

    @Test
    fun `a tablet's 1920x1200 fits an encoder that stops at 1920x1088`() {
        val fitted = EncoderSize.fit(1920, 1200, encoder(1920, 1088))
        assertTrue(fitted.first <= 1920 && fitted.second <= 1088)
        assertEquals(1088, fitted.second)
        assertEquals(0, fitted.first % 16)
        assertEquals(0, fitted.second % 16)
        assertEquals(1.6, shape(fitted), 0.01)
    }

    @Test
    fun `turned the other way it fits the same encoder's width`() {
        // Portrait on an encoder whose limit is landscape-shaped.
        val fitted = EncoderSize.fit(1200, 1920, encoder(1920, 1088))
        assertTrue(fitted.second <= 1088)
        assertEquals(0.625, shape(fitted), 0.01)
    }

    @Test
    fun `an area limit scales both sides down by the same amount`() {
        // 1920x1088 is 8160 blocks; 1920x1200 is 9000.
        val fitted = EncoderSize.fit(1920, 1200, blocks(8160))
        val (w, h) = fitted
        assertTrue(((w + 15) / 16) * ((h + 15) / 16) <= 8160)
        assertTrue("as large as it goes: $fitted", w >= 1800)
        assertEquals(1.6, shape(fitted), 0.01)
    }

    @Test
    fun `sides follow the encoder's own alignment too`() {
        val fitted = EncoderSize.fit(1920, 1200, encoder(1800, 1800, align = 32))
        assertEquals(0, fitted.first % 32)
        assertEquals(0, fitted.second % 32)
        assertTrue(fitted.first <= 1800)
    }

    @Test
    fun `an encoder that takes nothing gets the size asked for, to fail as before`() {
        val none = EncoderSize.Limits(2, 2) { _, _ -> false }
        assertEquals(1920 to 1200, EncoderSize.fit(1920, 1200, none))
    }
}
