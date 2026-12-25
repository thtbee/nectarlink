// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PointerEntryTest {
    private val width = 1080
    private val height = 2400

    /** Where a pointer at ([x], [y]) ends up after ([dx], [dy]) counts of [scale], held on the screen. */
    private fun moved(x: Float, y: Float, dx: Int, dy: Int, scale: Float): Pair<Float, Float> =
        (x + dx * scale).coerceIn(0f, width - 1f) to (y + dy * scale).coerceIn(0f, height - 1f)

    @Test
    fun `the push into the corner gets there wherever the pointer starts, at any pointer speed`() {
        for (speed in -7..7) {
            val scale = Math.pow(2.0, speed / 4.0).toFloat()
            for (left in listOf(true, false)) {
                for (top in listOf(true, false)) {
                    val (dx, dy) = PointerEntry.toCorner(left, top, width, height, scale = null)
                    // From the far corner, the worst start.
                    val start = (if (left) width - 1f else 0f) to (if (top) height - 1f else 0f)
                    val (x, y) = moved(start.first, start.second, dx, dy, scale)
                    assertEquals("speed $speed", PointerEntry.edgeX(left, width), x, 0f)
                    assertEquals("speed $speed", PointerEntry.cornerY(top, height), y, 0f)
                }
            }
        }
    }

    @Test
    fun `with the scale known the push is short, but still gets there`() {
        val scale = 2.38f
        val (dx, dy) = PointerEntry.toCorner(left = false, top = true, width, height, scale)
        assertTrue(dx in 1..(width / scale * 1.5f).toInt())
        assertTrue(-dy in 1..(height / scale * 1.5f).toInt())
        // Even if Android moves each count a little less than measured.
        val (x, y) = moved(0f, height - 1f, dx, dy, scale * 0.85f)
        assertEquals(width - 1f, x, 0f)
        assertEquals(0f, y, 0f)
    }

    @Test
    fun `it starts from the corner nearer the height the mouse came in at`() {
        assertTrue(PointerEntry.fromTop(PointerEntry.targetY(0.1f, height), height))
        assertTrue(PointerEntry.fromTop(PointerEntry.targetY(0.5f, height), height))
        assertFalse(PointerEntry.fromTop(PointerEntry.targetY(0.9f, height), height))
    }

    @Test
    fun `the pointer lands at the same height as the PC's mouse left, from the corner`() {
        val scale = 2.38f
        for (fraction in listOf(0f, 0.04f, 0.25f, 0.5f, 0.75f, 0.93f, 1f)) {
            val target = PointerEntry.targetY(fraction, height)
            val top = PointerEntry.fromTop(target, height)
            val from = PointerEntry.cornerY(top, height)
            val (_, y) = moved(width - 1f, from, 0, PointerEntry.countsTo(from, target, scale), scale)
            // Within half a count: the PC's own reckoning (0..1 of height - 1) matches.
            assertEquals("fraction $fraction", fraction * (height - 1), y, scale / 2)
        }
    }

    @Test
    fun `the probe stays on the screen and points away from the corner`() {
        val down = PointerEntry.probeCounts(top = true, height)
        val up = PointerEntry.probeCounts(top = false, height)
        assertEquals(100, down)
        assertEquals(-100, up)
        // At the fastest pointer speed, from the bottom corner, on a short landscape screen.
        val short = PointerEntry.probeCounts(top = false, 720)
        assertTrue(719f + short * 3.37f > 0f)
    }

    @Test
    fun `the scale comes from the probe, not from where the corner was assumed`() {
        // The probe started 4 pixels off the corner: measured from where it really was.
        assertEquals(2.38f, PointerEntry.scaleFrom(4f, 4f + 238f, 100)!!, 1e-4f)
        assertEquals(2.38f, PointerEntry.scaleFrom(2399f, 2399f - 238f, -100)!!, 1e-4f)
        // Didn't move, or moved the wrong way: the phone isn't taking the mouse.
        assertNull(PointerEntry.scaleFrom(10f, 10f, 100))
        assertNull(PointerEntry.scaleFrom(10f, 5f, 100))
        assertNull(PointerEntry.scaleFrom(10f, 20f, 0))
    }

    @Test
    fun `a pointer seen off the target is put back on the edge at the right height`() {
        val scale = 2.38f
        val target = PointerEntry.targetY(0.93f, height)
        // Right where it should be: nothing to do.
        assertEquals(0 to 0, PointerEntry.correction(width - 1f, target + 1f, left = false, width, target, scale))
        // A report the phone lost left it a third of the way across and short of the height.
        val (dx, dy) = PointerEntry.correction(735f, target - 120f, left = false, width, target, scale)
        val (x, y) = moved(735f, target - 120f, dx, dy, scale)
        assertEquals(width - 1f, x, 0f)
        assertEquals(target, y, scale / 2)
        // On the left edge, back to column 0.
        val (lx, _) = PointerEntry.correction(40f, target, left = true, width, target, scale)
        assertTrue(lx < 0)
    }

    @Test
    fun `at the top and bottom edges it lands as far across as the PC's mouse left`() {
        val scale = 2.38f
        for (edge in FacingEdge.entries) {
            assertEquals(edge, FacingEdge.parse(edge.wire))
            for (fraction in listOf(0f, 0.25f, 0.5f, 0.93f, 1f)) {
                val across = edge.across(width, height)
                val length = edge.along(width, height)
                val target = PointerEntry.targetY(fraction, length)
                val near = PointerEntry.fromTop(target, length)
                // Into the corner from the middle of the screen, then along the edge.
                val corner = PointerEntry.toCorner(edge.first, near, across, length, scale)
                val (cx, cy) = edge.turn(corner.first, corner.second)
                val (x1, y1) = moved(width / 2f, height / 2f, cx, cy, scale)
                val from = PointerEntry.cornerY(near, length)
                val (dx, dy) = edge.turn(0, PointerEntry.countsTo(from, target, scale))
                val (x, y) = moved(x1, y1, dx, dy, scale)
                val (off, at) = edge.turn(x, y)
                assertEquals("$edge", PointerEntry.edgeX(edge.first, across), off, 0f)
                assertEquals("$edge $fraction", fraction * (length - 1), at, scale / 2 + 0.01f)
                assertEquals(0 to 0, PointerEntry.correction(off, at, edge.first, across, target, scale))
            }
        }
        assertNull(FacingEdge.parse("middle"))
        assertTrue(FacingEdge.BOTTOM.level && !FacingEdge.BOTTOM.first)
    }

    @Test
    fun `reports go a burst at a time, with a pause before the next`() {
        val pacer = ReportPacer(burst = 8, pauseNs = 2_000_000L)
        var now = 1_000_000_000L
        repeat(8) {
            assertEquals(0L, pacer.delayFor(now))
            pacer.wrote(now)
            now += 10_000L
        }
        // The ninth waits until 2 ms after the first.
        val wait = pacer.delayFor(now)
        assertEquals(2_000_000L - 80_000L, wait)
        now += wait
        assertEquals(0L, pacer.delayFor(now))
        pacer.wrote(now)
        // And starts the next burst.
        repeat(7) {
            now += 10_000L
            assertEquals(0L, pacer.delayFor(now))
            pacer.wrote(now)
        }
        assertTrue(pacer.delayFor(now + 10_000L) > 0L)
    }

    @Test
    fun `reports spread out over time never wait`() {
        val pacer = ReportPacer(burst = 8, pauseNs = 2_000_000L)
        var now = 5_000_000_000L
        repeat(100) {
            assertEquals(0L, pacer.delayFor(now))
            pacer.wrote(now)
            now += 1_000_000L // A 1000 Hz mouse.
        }
    }

    @Test
    fun `a burst never holds more reports than the kernel's queue`() {
        // 64 events, and a report with x, y, wheel and a button change is five.
        val pacer = ReportPacer()
        var now = 0L
        var inBurst = 0
        var most = 0
        repeat(200) {
            val wait = pacer.delayFor(now)
            if (wait > 0) {
                now += wait
                inBurst = 0
            }
            pacer.wrote(now)
            inBurst++
            most = maxOf(most, inBurst)
        }
        assertTrue(most * 5 < 64)
    }
}
