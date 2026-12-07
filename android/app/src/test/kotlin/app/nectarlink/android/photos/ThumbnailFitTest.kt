// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.photos

import org.junit.Assert.assertEquals
import org.junit.Test

/** Previews sent with a new photo fit the protocol's 512 px bound on the longer side. */
class ThumbnailFitTest {
    @Test
    fun `a screenshot thumbnail larger than asked is scaled to fit`() {
        // Android 10+ can hand back half the screen for a 512 px request.
        assertEquals(230 to 512, RecentPhotos.fitWithin(540, 1200, 512))
        assertEquals(512 to 383, RecentPhotos.fitWithin(571, 428, 512))
    }

    @Test
    fun `a thumbnail that fits is left alone`() {
        assertEquals(512 to 384, RecentPhotos.fitWithin(512, 384, 512))
        assertEquals(96 to 96, RecentPhotos.fitWithin(96, 96, 512))
    }

    @Test
    fun `a very thin image keeps at least a pixel`() {
        assertEquals(512 to 1, RecentPhotos.fitWithin(5000, 2, 512))
        assertEquals(0 to 0, RecentPhotos.fitWithin(0, 0, 512))
    }
}
