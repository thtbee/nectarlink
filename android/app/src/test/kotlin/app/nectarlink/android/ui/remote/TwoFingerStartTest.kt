// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import org.junit.Assert.assertEquals
import org.junit.Test

/** Two fingers on the PC's screen: a scroll or a pinch, measured from when both were down. */
class TwoFingerStartTest {
    private val slop = 8f

    @Test
    fun twoFingersDraggingTogetherScrollThePc() {
        val start = TwoFingerStart()
        // The second finger lands 200 px from the first: Compose counts only the first.
        assertEquals(TwoFingerKind.Undecided, start.kind(1, 0f, 100f, 500f, slop, viewOnly = false))
        // Both down now: the spread is half their distance, which isn't a pinch.
        assertEquals(TwoFingerKind.Undecided, start.kind(2, 100f, 200f, 500f, slop, viewOnly = false))
        assertEquals(TwoFingerKind.Undecided, start.kind(2, 100f, 200f, 495f, slop, viewOnly = false))
        assertEquals(TwoFingerKind.Scroll, start.kind(2, 101f, 200f, 470f, slop, viewOnly = false))
    }

    @Test
    fun twoFingersSpreadingZoom() {
        val start = TwoFingerStart()
        assertEquals(TwoFingerKind.Undecided, start.kind(1, 0f, 100f, 500f, slop, viewOnly = false))
        assertEquals(TwoFingerKind.Undecided, start.kind(2, 100f, 200f, 500f, slop, viewOnly = false))
        assertEquals(TwoFingerKind.Zoom, start.kind(2, 130f, 200f, 502f, slop, viewOnly = false))
    }

    @Test
    fun drawingZoomedInAnyMoveMovesTheView() {
        val start = TwoFingerStart()
        start.kind(1, 0f, 100f, 500f, slop, viewOnly = true)
        start.kind(2, 100f, 200f, 500f, slop, viewOnly = true)
        assertEquals(TwoFingerKind.Zoom, start.kind(2, 100f, 200f, 470f, slop, viewOnly = true))
    }

    @Test
    fun aFingerLandingOrLiftingStartsOver() {
        val start = TwoFingerStart()
        start.kind(1, 0f, 100f, 500f, slop, viewOnly = false)
        start.kind(2, 100f, 200f, 500f, slop, viewOnly = false)
        // A third finger: the centroid jumps, but that's no move of the fingers.
        assertEquals(TwoFingerKind.Undecided, start.kind(3, 120f, 300f, 450f, slop, viewOnly = false))
        assertEquals(TwoFingerKind.Undecided, start.kind(3, 121f, 300f, 448f, slop, viewOnly = false))
        // One lifts, and lands again: measured from the new start.
        assertEquals(TwoFingerKind.Undecided, start.kind(1, 0f, 100f, 500f, slop, viewOnly = false))
        assertEquals(TwoFingerKind.Undecided, start.kind(2, 100f, 200f, 500f, slop, viewOnly = false))
        assertEquals(TwoFingerKind.Scroll, start.kind(2, 100f, 200f, 530f, slop, viewOnly = false))
    }
}
