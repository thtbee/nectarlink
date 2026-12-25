// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MouseModeMathTest {
    @Test
    fun movesClampToUnitBoundsAndHandleBadInputs() {
        val rightEdge = MouseModeMath.movePointer(
            pos = PointerPos(0.95f, 0.95f),
            dxPx = 500f,
            dyPx = 500f,
            viewportWidth = 1000f,
            viewportHeight = 500f,
            zoomScale = 1f,
            sensitivity = 1f,
        )
        assertEquals(1f, rightEdge.x, 1e-6f)
        assertEquals(1f, rightEdge.y, 1e-6f)

        val leftEdge = MouseModeMath.movePointer(
            pos = PointerPos(0.05f, 0.05f),
            dxPx = -500f,
            dyPx = -500f,
            viewportWidth = 1000f,
            viewportHeight = 500f,
            zoomScale = 1f,
            sensitivity = 1f,
        )
        assertEquals(0f, leftEdge.x, 1e-6f)
        assertEquals(0f, leftEdge.y, 1e-6f)

        val nanMove = MouseModeMath.movePointer(
            pos = PointerPos(0.4f, 0.6f),
            dxPx = Float.NaN,
            dyPx = Float.POSITIVE_INFINITY,
            viewportWidth = 1000f,
            viewportHeight = 500f,
            zoomScale = Float.NaN,
            sensitivity = -2f,
        )
        assertEquals(0.4f, nanMove.x, 1e-6f)
        assertEquals(0.6f, nanMove.y, 1e-6f)
    }

    @Test
    fun moveScalesWithZoomAndSensitivity() {
        val base = MouseModeMath.movePointer(
            pos = PointerPos(0.5f, 0.5f),
            dxPx = 160f,
            dyPx = 90f,
            viewportWidth = 1600f,
            viewportHeight = 900f,
            zoomScale = 1f,
            sensitivity = 1f,
        )
        assertEquals(0.6f, base.x, 1e-5f)
        assertEquals(0.6f, base.y, 1e-5f)

        // Zoomed 2x: same finger move covers half the PC distance (twice as fine).
        val zoomed = MouseModeMath.movePointer(
            pos = PointerPos(0.5f, 0.5f),
            dxPx = 160f,
            dyPx = 90f,
            viewportWidth = 1600f,
            viewportHeight = 900f,
            zoomScale = 2f,
            sensitivity = 1f,
        )
        assertEquals(0.55f, zoomed.x, 1e-5f)
        assertEquals(0.55f, zoomed.y, 1e-5f)

        // Sensitivity 1.5x moves 1.5x further.
        val faster = MouseModeMath.movePointer(
            pos = PointerPos(0.5f, 0.5f),
            dxPx = 160f,
            dyPx = 90f,
            viewportWidth = 1600f,
            viewportHeight = 900f,
            zoomScale = 1f,
            sensitivity = 1.5f,
        )
        assertEquals(0.65f, faster.x, 1e-5f)
        assertEquals(0.65f, faster.y, 1e-5f)
    }

    @Test
    fun panKeepsPointerInsideMiddleEightyPercentAndClampsToFrame() {
        // Unzoomed never pans.
        val unzoomed = PcZoom()
        assertEquals(unzoomed, MouseModeMath.panToKeepPointer(unzoomed, PointerPos(0.99f, 0.01f)))

        // Zoom 2x showing left/top half (0.0..0.5 on each axis); middle 80% is 0.05..0.45.
        val zoom = PcZoom(scale = 2f, x = 0f, y = 0f)
        // Inside middle 80%: no pan.
        assertEquals(zoom, MouseModeMath.panToKeepPointer(zoom, PointerPos(0.25f, 0.25f)))
        assertEquals(zoom, MouseModeMath.panToKeepPointer(zoom, PointerPos(0.45f, 0.05f)))

        // Past the 90% right/bottom edge: pans to keep pointer at 90% of visible frame.
        val pannedRight = MouseModeMath.panToKeepPointer(zoom, PointerPos(0.48f, 0.48f))
        val visibleX = 0.48f * pannedRight.scale + pannedRight.x
        val visibleY = 0.48f * pannedRight.scale + pannedRight.y
        assertEquals(1f - MouseModeMath.PAN_MARGIN, visibleX, 1e-5f)
        assertEquals(1f - MouseModeMath.PAN_MARGIN, visibleY, 1e-5f)

        // All the way to the PC's far edge: clamps to 1 - scale (no black border).
        val atFarEdge = MouseModeMath.panToKeepPointer(zoom, PointerPos(1f, 1f))
        assertEquals(-1f, atFarEdge.x, 1e-5f)
        assertEquals(-1f, atFarEdge.y, 1e-5f)

        // From far-right view (x = -1, showing 0.5..1.0), moving past left 10% (0.55) pans left.
        val pannedLeft = MouseModeMath.panToKeepPointer(atFarEdge, PointerPos(0.52f, 0.52f))
        assertEquals(MouseModeMath.PAN_MARGIN, 0.52f * pannedLeft.scale + pannedLeft.x, 1e-5f)
        assertEquals(MouseModeMath.PAN_MARGIN, 0.52f * pannedLeft.scale + pannedLeft.y, 1e-5f)

        // All the way back to (0, 0): clamps cleanly at 0.
        val atOrigin = MouseModeMath.panToKeepPointer(atFarEdge, PointerPos(0f, 0f))
        assertEquals(0f, atOrigin.x, 1e-5f)
        assertEquals(0f, atOrigin.y, 1e-5f)
    }

    @Test
    fun clampPointerToVisibleBringsOffscreenPointerIntoZoomedView() {
        // Showing right half (0.5..1.0) and bottom half (0.5..1.0).
        val zoom = PcZoom(scale = 2f, x = -1f, y = -1f)
        val alreadyInside = PointerPos(0.75f, 0.8f)
        assertEquals(alreadyInside, MouseModeMath.clampPointerToVisible(alreadyInside, zoom))

        val offscreen = MouseModeMath.clampPointerToVisible(PointerPos(0.1f, 0.2f), zoom)
        assertEquals(0.5f, offscreen.x, 1e-5f)
        assertEquals(0.5f, offscreen.y, 1e-5f)
    }

    @Test
    fun pointerInContainerMapsThroughViewportAndZoom() {
        val vp = PcMirrorMath.computeVideoViewport(2000f, 900f, 16f / 9f) // 1600x900 at left=200
        val (cx, cy) = MouseModeMath.pointerInContainer(PointerPos(0.5f, 0.5f), vp, PcZoom())
        assertEquals(1000f, cx, 1e-4f)
        assertEquals(450f, cy, 1e-4f)

        // Zoom 2x anchored at top-left: PC (0.25, 0.25) is now at the centre of the viewport.
        val (zx, zy) = MouseModeMath.pointerInContainer(
            PointerPos(0.25f, 0.25f),
            vp,
            PcZoom(scale = 2f, x = 0f, y = 0f),
        )
        assertEquals(1000f, zx, 1e-4f)
        assertEquals(450f, zy, 1e-4f)
    }

    @Test
    fun holdThresholdRequiresFourHundredMsWhileStill() {
        assertFalse(MouseModeMath.isHoldDragReady(elapsedMs = 399L, totalMovedPx = 0f, holdSlopPx = 24f))
        assertTrue(MouseModeMath.isHoldDragReady(elapsedMs = 400L, totalMovedPx = 0f, holdSlopPx = 24f))
        assertTrue(MouseModeMath.isHoldDragReady(elapsedMs = 450L, totalMovedPx = 24f, holdSlopPx = 24f))
        assertFalse(MouseModeMath.isHoldDragReady(elapsedMs = 450L, totalMovedPx = 24.5f, holdSlopPx = 24f))
        assertFalse(MouseModeMath.isHoldDragReady(elapsedMs = 500L, totalMovedPx = Float.NaN, holdSlopPx = 24f))
    }

    @Test
    fun moveThrottleEnforcesSixteenMsInterval() {
        assertTrue(MouseModeMath.shouldSendMove(nowMs = 100L, lastSentMs = 0L))
        assertFalse(MouseModeMath.shouldSendMove(nowMs = 115L, lastSentMs = 100L))
        assertTrue(MouseModeMath.shouldSendMove(nowMs = 116L, lastSentMs = 100L))
        assertTrue(MouseModeMath.shouldSendMove(nowMs = 150L, lastSentMs = 100L))
    }

    @Test
    fun initialPointerUsesLastTouchOrCentre() {
        assertEquals(PointerPos(0.5f, 0.5f), MouseModeMath.initialPointer(null))
        assertEquals(PointerPos(0.2f, 0.8f), MouseModeMath.initialPointer(PointerPos(0.2f, 0.8f)))
        assertEquals(PointerPos(0f, 1f), MouseModeMath.initialPointer(PointerPos(-0.3f, 1.4f)))
    }

    @Test
    fun perPcControlModePrefsRoundTripAndForget() {
        val store = InMemoryModeStore()

        // Default is Touch for any unseen PC.
        assertEquals(PcControlMode.Touch, PcControlModePrefs.get(store, "pc-a"))
        assertEquals("pc_mirror_mode_pc-a", PcControlModePrefs.prefKey("pc-a"))

        // Setting Mouse for pc-a does not affect pc-b.
        PcControlModePrefs.set(store, "pc-a", PcControlMode.Mouse)
        assertEquals(PcControlMode.Mouse, PcControlModePrefs.get(store, "pc-a"))
        assertEquals(PcControlMode.Touch, PcControlModePrefs.get(store, "pc-b"))
        assertEquals("mouse", store.getString("pc_mirror_mode_pc-a"))

        // Switching back to Touch persists "touch".
        PcControlModePrefs.set(store, "pc-a", PcControlMode.Touch)
        assertEquals(PcControlMode.Touch, PcControlModePrefs.get(store, "pc-a"))
        assertEquals("touch", store.getString("pc_mirror_mode_pc-a"))

        // Unpairing removes the preference key cleanly.
        PcControlModePrefs.set(store, "pc-a", PcControlMode.Mouse)
        PcControlModePrefs.forget(store, "pc-a")
        assertFalse(store.contains("pc_mirror_mode_pc-a"))
        assertEquals(PcControlMode.Touch, PcControlModePrefs.get(store, "pc-a"))

        // Unknown values decode safely to Touch.
        assertEquals(PcControlMode.Touch, PcControlModePrefs.decode("unexpected"))
        assertEquals(PcControlMode.Touch, PcControlModePrefs.decode(null))

        // One-time Mouse hint returns true once and false thereafter.
        assertTrue(PcControlModePrefs.takeMouseHint(store))
        assertFalse(PcControlModePrefs.takeMouseHint(store))
    }

    private class InMemoryModeStore : PcControlModePrefs.Store {
        private val data = LinkedHashMap<String, Any>()

        fun contains(key: String): Boolean = data.containsKey(key)
        override fun getString(key: String): String? = data[key] as? String
        override fun putString(key: String, value: String) {
            data[key] = value
        }
        override fun remove(key: String) {
            data.remove(key)
        }
        override fun getBoolean(key: String): Boolean = data[key] as? Boolean ?: false
        override fun putBoolean(key: String, value: Boolean) {
            data[key] = value
        }
    }
}
