// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.photos

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Previews and thumbnails fit their side and byte caps. */
class ThumbnailFitTest {
    @Test
    fun `a screenshot thumbnail larger than asked is scaled to fit`() {
        // Android 10+ can hand back half the screen for a 512 px request.
        assertEquals(230 to 512, fitWithin(540, 1200, 512))
        assertEquals(512 to 383, fitWithin(571, 428, 512))
        assertEquals(256 to 192, fitWithin(1024, 768, THUMB_PX))
    }

    @Test
    fun `a thumbnail that fits is left alone`() {
        assertEquals(512 to 384, fitWithin(512, 384, 512))
        assertEquals(96 to 96, fitWithin(96, 96, 512))
        assertEquals(120 to 200, fitWithin(120, 200, THUMB_PX))
    }

    @Test
    fun `a very thin image keeps at least a pixel`() {
        assertEquals(512 to 1, fitWithin(5000, 2, 512))
        assertEquals(0 to 0, fitWithin(0, 0, 512))
    }

    @Test
    fun `sampleSizeFor picks a power of two that keeps at least targetPx`() {
        assertEquals(1, sampleSizeFor(200, 150, 256))
        assertEquals(1, sampleSizeFor(400, 300, 256))
        assertEquals(2, sampleSizeFor(600, 400, 256))
        assertEquals(4, sampleSizeFor(1200, 900, 256))
        assertEquals(8, sampleSizeFor(4000, 3000, 256))
    }

    @Test
    fun `encodeWithinBudget steps quality down until the JPEG fits`() {
        val qualitiesTried = mutableListOf<Int>()
        val encoded = encodeWithinBudget(MAX_THUMB_BYTES) { quality, out ->
            qualitiesTried += quality
            // Quality 82 and 67 exceed 32 KiB; quality 52 fits exactly.
            val size = when (quality) {
                82 -> MAX_THUMB_BYTES + 4096
                67 -> MAX_THUMB_BYTES + 1
                else -> MAX_THUMB_BYTES
            }
            out.write(ByteArray(size) { quality.toByte() })
            true
        }
        assertEquals(listOf(82, 67, 52), qualitiesTried)
        assertEquals(MAX_THUMB_BYTES, encoded?.size)
        assertArrayEquals(ByteArray(MAX_THUMB_BYTES) { 52.toByte() }, encoded)
    }

    @Test
    fun `encodeWithinBudget returns null when even minimum quality exceeds cap or encoder fails`() {
        val qualitiesTried = mutableListOf<Int>()
        val tooBig = encodeWithinBudget(100) { quality, out ->
            qualitiesTried += quality
            out.write(ByteArray(101))
            true
        }
        assertNull(tooBig)
        assertEquals(listOf(82, 67, 52, 37), qualitiesTried)

        assertNull(encodeWithinBudget(100) { _, _ -> false })
        assertNull(encodeWithinBudget(100) { _, _ -> true })
        assertNull(encodeWithinBudget(0) { _, out -> out.write(1); true })
    }
}
