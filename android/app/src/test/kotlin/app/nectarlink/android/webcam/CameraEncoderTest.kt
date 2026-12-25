// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.webcam

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CameraEncoderTest {
    @Test
    fun `normalizes resolution height and selects matching width and bitrate`() {
        assertEquals(720, CameraEncoder.normalizeHeight(720, supports4k = false))
        assertEquals(1080, CameraEncoder.normalizeHeight(1080, supports4k = false))
        assertEquals(1080, CameraEncoder.normalizeHeight(2160, supports4k = false))
        assertEquals(2160, CameraEncoder.normalizeHeight(2160, supports4k = true))

        assertEquals(1280, CameraEncoder.widthForHeight(720))
        assertEquals(1920, CameraEncoder.widthForHeight(1080))
        assertEquals(3840, CameraEncoder.widthForHeight(2160))

        assertEquals(4_000_000, CameraEncoder.bitrateForHeight(720))
        assertEquals(8_000_000, CameraEncoder.bitrateForHeight(1080))
        assertEquals(20_000_000, CameraEncoder.bitrateForHeight(2160))
    }

    @Test
    fun `the pc hears the rate the camera really gives`() {
        assertEquals(60, CameraEncoder.fpsFor(60, listOf(15, 30, 60)))
        assertEquals(30, CameraEncoder.fpsFor(60, listOf(15, 30)))
        assertEquals(30, CameraEncoder.fpsFor(60, emptyList()))
        assertEquals(24, CameraEncoder.fpsFor(24, listOf(30)))
    }

    @Test
    fun `drops stale or stopped codec surface updates while still allowing preview detach`() {
        assertTrue(CameraEncoder.shouldApplyCodecSurface(running = true, isCurrentCodec = true))
        assertFalse(CameraEncoder.shouldApplyCodecSurface(running = false, isCurrentCodec = true))
        assertFalse(CameraEncoder.shouldApplyCodecSurface(running = true, isCurrentCodec = false))
        assertFalse(CameraEncoder.shouldApplyCodecSurface(running = false, isCurrentCodec = false))

        assertTrue(CameraEncoder.shouldApplyPreviewTarget(running = true, detaching = false))
        assertFalse(CameraEncoder.shouldApplyPreviewTarget(running = false, detaching = false))
        assertTrue(CameraEncoder.shouldApplyPreviewTarget(running = false, detaching = true))
    }
}
