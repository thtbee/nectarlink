// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class MouseBallisticsTest {
    private val ms = 1_000_000L

    /** Counts a second for [mm] a second, at Android's 800 counts to the inch. */
    private fun counts(mm: Float) = mm / 25.4f * 800f

    @Test
    fun `the new curve leaves slow moves alone and speeds fast ones up as AOSP's does`() {
        val curve = MouseBallistics.NewCurve
        assertEquals(1f, curve.gain(0f), 0f)
        assertEquals(1f, curve.gain(counts(20f)), 1e-4f)
        // 4.79 - 51.254 / 40, over 3.19.
        assertEquals((4.79f - 51.254f / 40f) / 3.19f, curve.gain(counts(40f)), 1e-3f)
        // Very fast: towards 15.04 / 3.19.
        assertEquals(15.04f / 3.19f, curve.gain(counts(1_000_000f)), 0.01f)
        // No jump where one segment meets the next.
        for (edge in listOf(32.002f, 52.83f, 119.124f)) {
            assertEquals(curve.gain(counts(edge - 0.01f)), curve.gain(counts(edge + 0.01f)), 0.01f)
        }
    }

    @Test
    fun `the old curve speeds up between 500 and 3000 pixels a second`() {
        val curve = MouseBallistics.OldCurve(pixelsPerCount = 2f)
        assertEquals(1f, curve.gain(200f), 0f)
        assertEquals(2f, curve.gain(875f), 1e-4f)
        assertEquals(3f, curve.gain(5000f), 0f)
    }

    @Test
    fun `the curve is told from how far a count moved the pointer at rest`() {
        // pointer_speed 0: the new curve moves 0.64 * 3.19 pixels a count, the old one 1.
        assertSame(MouseBallistics.NewCurve, MouseBallistics.detect(2.0416f, 0))
        assertTrue(MouseBallistics.detect(1f, 0) is MouseBallistics.OldCurve)
        // pointer_speed 7: 4.08 against 3.36.
        assertSame(MouseBallistics.NewCurve, MouseBallistics.detect(4.08f, 7))
        assertTrue(MouseBallistics.detect(3.36f, 7) is MouseBallistics.OldCurve)
        // Neither: a maker's own, left to Android.
        assertNull(MouseBallistics.detect(1.5f, 0))
        assertNull(MouseBallistics.detect(0f, 0))
    }

    @Test
    fun `a move from rest goes out whole`() {
        val ballistics = MouseBallistics(MouseBallistics.NewCurve)
        assertEquals(MouseBallistics.Report(10, -4, 10f, -4f), ballistics.next(0L, 10f, -4f))
    }

    @Test
    fun `less than half a count waits for the next move`() {
        assertNull(MouseBallistics(MouseBallistics.NewCurve).next(0L, 0.3f, 0.2f))
    }

    @Test
    fun `a steady move sends fewer counts as Android speeds it up`() {
        val ballistics = MouseBallistics(MouseBallistics.NewCurve)
        // 10 counts every 5 ms: 2000 counts, 63.5 mm a second.
        for (i in 0 until 10) ballistics.sent(i * 5 * ms, 10, 0)
        val gain = MouseBallistics.NewCurve.gain(2000f)
        assertTrue(gain > 1.3f)
        // Asked for what 10 counts at that speed move, it sends 10.
        val report = ballistics.next(50 * ms, 10f * gain, 0f)!!
        assertEquals(10, report.dx)
        assertEquals(0, report.dy)
        assertEquals(10f * gain, report.movedX, 0.05f)
    }

    @Test
    fun `the pointer goes as far as the PC counted however fast it moves`() {
        for (step in listOf(1, 3, 8, 20, 60)) {
            val ballistics = MouseBallistics(MouseBallistics.NewCurve)
            var owedX = 0f
            var owedY = 0f
            var movedX = 0f
            var movedY = 0f
            var sentX = 0
            for (i in 0 until 200) {
                owedX += step
                owedY -= step / 2
                var time = i * 4 * ms
                while (true) {
                    val report = ballistics.next(time, owedX, owedY) ?: break
                    owedX -= report.movedX
                    owedY -= report.movedY
                    movedX += report.movedX
                    movedY += report.movedY
                    sentX += report.dx
                    time += 1000
                }
            }
            assertEquals("step $step", 200f * step, movedX, 2f)
            assertEquals("step $step", -200f * (step / 2), movedY, 2f)
            if (step >= 8) assertTrue("step $step sent $sentX", sentX < 200 * step)
        }
    }

    @Test
    fun `after a pause the next move is at rest again`() {
        val ballistics = MouseBallistics(MouseBallistics.NewCurve)
        for (i in 0 until 10) ballistics.sent(i * 2 * ms, 30, 0)
        assertTrue(ballistics.next(20 * ms, 30f, 0f)!!.dx < 30)
        // 40 ms still: Android takes the pointer to have stopped.
        assertEquals(MouseBallistics.Report(30, 0, 30f, 0f), ballistics.next(80 * ms, 30f, 0f))
    }

    @Test
    fun `a report moves at most 127 counts each way`() {
        val report = MouseBallistics(MouseBallistics.NewCurve).next(0L, 500f, 250f)!!
        assertEquals(127, report.dx)
        assertEquals(64, report.dy)
    }
}
