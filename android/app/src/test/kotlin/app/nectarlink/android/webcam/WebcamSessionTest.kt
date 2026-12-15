// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.webcam

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WebcamSessionTest {
    @Test
    fun `default session defers capability probing`() {
        val session = WebcamSession()
        assertFalse(session.supports4k)
        assertFalse(session.capabilitiesKnown)
        assertEquals(1280, session.width)
        assertEquals(720, session.height)
    }

    @Test
    fun `preserves a 4k choice while capabilities are still unknown`() {
        val unknown = WebcamSession(capabilitiesKnown = false, supports4k = false)
        assertEquals(2160, WebcamService.normalizeRequestedHeight(2160, unknown))

        val no4k = WebcamSession(capabilitiesKnown = true, supports4k = false)
        assertEquals(1080, WebcamService.normalizeRequestedHeight(2160, no4k))

        val has4k = WebcamSession(capabilitiesKnown = true, supports4k = true)
        assertEquals(2160, WebcamService.normalizeRequestedHeight(2160, has4k))
    }

    @Test
    fun `probed capabilities resolve saved 4k choice and clamp zoom`() {
        val saved4k = WebcamSession(
            width = 3840,
            height = 2160,
            camera = "back",
            zoomRatio = 6f,
            maxZoomRatio = 8f,
            supports4k = false,
            capabilitiesKnown = false,
        )

        val supported = WebcamService.applyProbedCapabilities(
            session = saved4k,
            camera = "back",
            hasFlash = true,
            maxZoomRatio = 5f,
            supports4k = true,
        )
        assertTrue(supported.capabilitiesKnown)
        assertTrue(supported.supports4k)
        assertTrue(supported.hasFlash)
        assertEquals(3840, supported.width)
        assertEquals(2160, supported.height)
        assertEquals(5f, supported.zoomRatio, 0.001f)
        assertEquals(5f, supported.maxZoomRatio, 0.001f)

        val unsupported = WebcamService.applyProbedCapabilities(
            session = saved4k,
            camera = "back",
            hasFlash = false,
            maxZoomRatio = 4f,
            supports4k = false,
        )
        assertTrue(unsupported.capabilitiesKnown)
        assertFalse(unsupported.supports4k)
        assertEquals(1920, unsupported.width)
        assertEquals(1080, unsupported.height)
        assertEquals(4f, unsupported.zoomRatio, 0.001f)
    }

    @Test
    fun `stale camera probe is ignored and active live dimensions are preserved`() {
        val front = WebcamSession(
            active = true,
            width = 1080,
            height = 1920,
            camera = "front",
            capabilitiesKnown = false,
        )

        val stale = WebcamService.applyProbedCapabilities(
            session = front,
            camera = "back",
            hasFlash = true,
            maxZoomRatio = 8f,
            supports4k = true,
        )
        assertEquals(front, stale)

        val matching = WebcamService.applyProbedCapabilities(
            session = front,
            camera = "front",
            hasFlash = false,
            maxZoomRatio = 4f,
            supports4k = false,
        )
        assertTrue(matching.capabilitiesKnown)
        assertEquals(1080, matching.width)
        assertEquals(1920, matching.height)
    }

    @Test
    fun `notification fields deduplicate unchanged display values and distinguish pc or camera changes`() {
        val base = WebcamNotificationFields(
            pcId = "pc-1",
            pcName = "Desk",
            width = 1920,
            height = 1080,
            camera = "back",
        )
        assertEquals(base, base.copy())
        assertNotEquals(base, base.copy(pcId = "pc-2"))
        assertNotEquals(base, base.copy(pcName = "Studio"))
        assertNotEquals(base, base.copy(width = 1280, height = 720))
        assertNotEquals(base, base.copy(camera = "front"))
    }

    @Test
    fun `stale encoder state callback cannot flip a stopped or replaced session back to active`() {
        val stopped = WebcamSession(active = false, connecting = false, pcId = null, torchOn = false)
        val live = CameraLiveState(
            width = 1920,
            height = 1080,
            fps = 30,
            camera = "back",
            zoomRatio = 2f,
            minZoomRatio = 1f,
            maxZoomRatio = 4f,
            hasFlash = true,
            torchOn = true,
            supports4k = true,
        )

        // After stopStreaming() increments sessionSeq and clears current, a queued callback is dropped.
        assertNull(
            WebcamService.applyLiveStateIfCurrent(
                activeSeq = 2,
                callbackSeq = 1,
                isCurrentService = false,
                session = stopped,
                live = live,
            ),
        )
        // A replacement session on the same service also drops callbacks from the previous encoder.
        assertNull(
            WebcamService.applyLiveStateIfCurrent(
                activeSeq = 2,
                callbackSeq = 1,
                isCurrentService = true,
                session = stopped.copy(connecting = true, pcId = "pc-2"),
                live = live,
            ),
        )
        // A callback belonging to the active session applies all live fields.
        val applied = WebcamService.applyLiveStateIfCurrent(
            activeSeq = 2,
            callbackSeq = 2,
            isCurrentService = true,
            session = stopped.copy(connecting = true, pcId = "pc-2"),
            live = live,
        )
        assertNotNull(applied)
        assertTrue(applied!!.active)
        assertFalse(applied.connecting)
        assertEquals("pc-2", applied.pcId)
        assertEquals(1920, applied.width)
        assertEquals(1080, applied.height)
        assertTrue(applied.torchOn)
    }
}
