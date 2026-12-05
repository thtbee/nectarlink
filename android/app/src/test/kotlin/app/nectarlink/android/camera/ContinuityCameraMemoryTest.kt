// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.camera

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ContinuityCameraMemoryTest {
    @Test
    fun `camera captures are sampled near the output size`() {
        assertEquals(1, cameraJpegSampleSize(4000, 3000, 2400))
        assertEquals(2, cameraJpegSampleSize(8192, 6144, 2400))
        assertEquals(4, cameraJpegSampleSize(16384, 12288, 2400))
        val sample = cameraJpegSampleSize(20000, 15000, 2400)
        assertTrue(sample and (sample - 1) == 0)
        assertTrue(maxOf(20000, 15000) / sample < 4800)
    }
}
