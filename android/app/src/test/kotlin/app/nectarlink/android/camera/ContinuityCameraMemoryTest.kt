// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.camera

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ContinuityCameraMemoryTest {
    @Test
    fun `the capture screen stays with the PC it was opened for`() {
        val requests = ContinuityCameraRequests
        fun request(pc: String, id: String) = ContinuityCameraRequest(pc, id, "scan", pc)
        assertTrue(requests.add(request("desk", "one")))
        assertTrue("both can wait in a notification", requests.add(request("work", "two")))
        assertTrue(requests.takeScreen("desk"))
        assertTrue(!requests.takeScreen("work"))
        assertTrue(!requests.add(request("work", "three")))
        assertTrue(requests.isOpen("desk", "one"))
        assertTrue("the same PC may ask again", requests.add(request("desk", "four")))
        assertTrue("a picture for the earlier one isn't sent", !requests.isOpen("desk", "one"))
        // Done: the next PC's turn, also before the screen is gone.
        requests.clear("desk", "four")
        assertTrue(requests.add(request("work", "three")))
        assertTrue(requests.takeScreen("work"))
        requests.leaveScreen("desk")
        assertTrue("an old screen closing doesn't free it", requests.busyFor("desk"))
        requests.clear("work", "three")
        requests.leaveScreen("work")
        assertTrue(!requests.busyFor("desk"))
    }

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
