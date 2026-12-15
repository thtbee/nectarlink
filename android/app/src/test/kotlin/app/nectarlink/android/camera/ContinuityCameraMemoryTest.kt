// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.camera

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ContinuityCameraMemoryTest {
    @Test
    fun `recreation keeps edits only for the same capture`() {
        val model = CaptureModel()
        val first = model.edits("pc", "one", "scan")
        first.enhanceScan.value = false
        first.showRectifiedPreview.value = true
        val restored = model.edits("pc", "one", "scan")
        assertTrue(restored.showRectifiedPreview.value)
        assertTrue(!restored.enhanceScan.value)
        assertTrue(model.edits("other", "one", "scan").enhanceScan.value)
        assertTrue(model.edits("other", "two", "photo").mode.value == "photo")
    }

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
