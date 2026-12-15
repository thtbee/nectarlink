// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.notifications

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class PcNotificationPosterTest {
    @Test
    fun `notification icons are decoded at a bounded size`() {
        assertEquals(1, PcNotificationPoster.iconSampleSize(64, 64))
        assertEquals(2, PcNotificationPoster.iconSampleSize(512, 512))
        assertEquals(32, PcNotificationPoster.iconSampleSize(10000, 10000))
        val sample = PcNotificationPoster.iconSampleSize(30000, 20000)
        assertTrue(sample and (sample - 1) == 0)
        assertTrue(maxOf(30000, 20000) / sample <= 512)
    }
}
