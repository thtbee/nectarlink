// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.webcam

import android.hardware.camera2.CameraMetadata
import org.junit.Assert.assertEquals
import org.junit.Test

class WebcamControlMapTest {
    @Test
    fun `a step of exposure is in hundredths of a stop`() {
        assertEquals(33, WebcamControlMap.stepHundredths(1, 3))
        assertEquals(50, WebcamControlMap.stepHundredths(1, 2))
        assertEquals(100, WebcamControlMap.stepHundredths(1, 1))
        assertEquals(0, WebcamControlMap.stepHundredths(0, 1))
        assertEquals(0, WebcamControlMap.stepHundredths(1, 0))
    }

    @Test
    fun `an exposure asked for goes to the nearest step the camera has`() {
        // A camera with three steps to a stop and nine either side.
        assertEquals(0, WebcamControlMap.exposureIndex(0, 33, -9, 9))
        assertEquals(3, WebcamControlMap.exposureIndex(100, 33, -9, 9))
        assertEquals(-3, WebcamControlMap.exposureIndex(-100, 33, -9, 9))
        assertEquals(1, WebcamControlMap.exposureIndex(49, 33, -9, 9))
        assertEquals(2, WebcamControlMap.exposureIndex(50, 33, -9, 9))
        // Past what it has, it stays within it.
        assertEquals(9, WebcamControlMap.exposureIndex(600, 33, -9, 9))
        assertEquals(-9, WebcamControlMap.exposureIndex(-600, 33, -9, 9))
        // No step: nothing to set.
        assertEquals(0, WebcamControlMap.exposureIndex(100, 0, 0, 0))
    }

    @Test
    fun `a distance runs from the nearest the lens focuses to infinity`() {
        // Nearest 10 cm: 10 diopters.
        assertEquals(10f, WebcamControlMap.diopters(0, 10f), 0.0001f)
        assertEquals(5f, WebcamControlMap.diopters(500, 10f), 0.0001f)
        assertEquals(0f, WebcamControlMap.diopters(1000, 10f), 0.0001f)
        // Past the ends stays on them.
        assertEquals(10f, WebcamControlMap.diopters(-5, 10f), 0.0001f)
        assertEquals(0f, WebcamControlMap.diopters(2000, 10f), 0.0001f)
        for (distance in listOf(0, 250, 500, 999, 1000)) {
            assertEquals(distance, WebcamControlMap.distanceOf(WebcamControlMap.diopters(distance, 10f), 10f))
        }
        // A camera with fixed focus is at infinity.
        assertEquals(1000, WebcamControlMap.distanceOf(0f, 0f))
    }

    @Test
    fun `a camera offers the white balances it lists, in the order of the wire`() {
        val lists = intArrayOf(
            CameraMetadata.CONTROL_AWB_MODE_AUTO,
            CameraMetadata.CONTROL_AWB_MODE_CLOUDY_DAYLIGHT,
            CameraMetadata.CONTROL_AWB_MODE_INCANDESCENT,
            CameraMetadata.CONTROL_AWB_MODE_OFF,
        )
        assertEquals(listOf("auto", "locked", "incandescent", "cloudy"), WebcamControlMap.whiteBalanceModes(lists, true))
        assertEquals(listOf("auto", "incandescent", "cloudy"), WebcamControlMap.whiteBalanceModes(lists, false))
        // Without its own automatic mode, none is offered.
        assertEquals(
            emptyList<String>(),
            WebcamControlMap.whiteBalanceModes(intArrayOf(CameraMetadata.CONTROL_AWB_MODE_DAYLIGHT), true),
        )
    }
}
