// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class GamepadMathTest {
    @Test
    fun stickIsCentredInsideTheDeadZone() {
        assertEquals(0 to 0, GamepadMath.stick(3f, 3f, 100f))
        assertEquals(0 to 0, GamepadMath.stick(0f, 0f, 100f))
        assertEquals(0 to 0, GamepadMath.stick(50f, 0f, 0f))
    }

    @Test
    fun stickPointsUpWhenTheThumbGoesUpTheScreen() {
        assertEquals(0 to 32767, GamepadMath.stick(0f, -100f, 100f))
        assertEquals(0 to -32767, GamepadMath.stick(0f, 100f, 100f))
        assertEquals(32767 to 0, GamepadMath.stick(100f, 0f, 100f))
        assertEquals(-32767 to 0, GamepadMath.stick(-100f, 0f, 100f))
    }

    @Test
    fun stickStaysAtTheRimPastIt() {
        assertEquals(32767 to 0, GamepadMath.stick(400f, 0f, 100f))
        val (x, y) = GamepadMath.stick(300f, -300f, 100f)
        assertEquals(23170, x)
        assertEquals(23170, y)
    }

    @Test
    fun stickStretchesWhatsPastTheDeadZone() {
        val (half, _) = GamepadMath.stick(54f, 0f, 100f)
        assertEquals(16384, half, 200)
    }

    @Test
    fun dpadPressesOneOrTwoDirections() {
        assertEquals(0, GamepadMath.dpad(2f, 2f, 10f))
        assertEquals(PadSnapshot.RIGHT, GamepadMath.dpad(50f, 0f, 10f))
        assertEquals(PadSnapshot.UP, GamepadMath.dpad(0f, -50f, 10f))
        assertEquals(PadSnapshot.LEFT, GamepadMath.dpad(-50f, 5f, 10f))
        assertEquals(PadSnapshot.DOWN, GamepadMath.dpad(0f, 50f, 10f))
        assertEquals(PadSnapshot.UP or PadSnapshot.RIGHT, GamepadMath.dpad(40f, -40f, 10f))
        assertEquals(PadSnapshot.DOWN or PadSnapshot.LEFT, GamepadMath.dpad(-40f, 40f, 10f))
    }

    @Test
    fun aDiagonalIsNarrowerThanADirection() {
        fun at(degrees: Int): Int {
            val angle = Math.toRadians(degrees.toDouble())
            return GamepadMath.dpad((50 * Math.cos(angle)).toFloat(), (-50 * Math.sin(angle)).toFloat(), 10f)
        }
        val (up, down, left, right) = listOf(PadSnapshot.UP, PadSnapshot.DOWN, PadSnapshot.LEFT, PadSnapshot.RIGHT)
        val around = listOf(right, right or up, up, up or left, left, left or down, down, down or right)
        for ((i, bits) in around.withIndex()) {
            // 54 degrees for a direction, 36 for two of them.
            val half = if (i % 2 == 0) 26 else 17
            for (degrees in listOf(-half, 0, half)) assertEquals("${i * 45 + degrees} degrees", bits, at(i * 45 + degrees))
        }
    }

    @Test
    fun aHeldTriggerIsNeverTooLightAndFullAfterItsTravel() {
        assertEquals(64, GamepadMath.trigger(0f, 48f))
        assertEquals(40, GamepadMath.trigger(-30f, 48f))
        assertEquals(160, GamepadMath.trigger(24f, 48f), 1)
        assertEquals(255, GamepadMath.trigger(48f, 48f))
        assertEquals(255, GamepadMath.trigger(500f, 48f))
        assertEquals("no travel to pull it over", 255, GamepadMath.trigger(0f, 0f))
    }

    @Test
    fun onlyButtonsAndATriggersPressOrReleaseAreUrgent() {
        val driving = PadSnapshot(rt = 120, lx = 9000)
        assertTrue(driving.isUrgentAfter(PadSnapshot(lx = 9000)))
        assertTrue(PadSnapshot(lx = 9000).isUrgentAfter(driving))
        assertTrue(driving.copy(buttons = PadSnapshot.A).isUrgentAfter(driving))
        assertTrue(driving.copy(lt = 255).isUrgentAfter(driving))
        // Partway from one place to the next: the newest is enough.
        assertFalse(driving.copy(rt = 180).isUrgentAfter(driving))
        assertFalse(driving.copy(rt = 254, lx = -500).isUrgentAfter(driving))
        // Pressed fully counts, easing off doesn't.
        assertTrue(driving.copy(rt = 255).isUrgentAfter(driving))
        assertFalse(driving.isUrgentAfter(driving.copy(rt = 255)))
    }

    @Test
    fun mergeCombinesTouchAndPhysicalController() {
        val touch = PadSnapshot(
            buttons = PadSnapshot.A or PadSnapshot.RESERVED_BIT,
            lt = 100,
            rt = 0,
            lx = 12000,
            ly = -8000,
            rx = 5000,
            ry = 4000,
        )
        val physical = PadSnapshot(
            buttons = PadSnapshot.B or PadSnapshot.RB,
            lt = 40,
            rt = 200,
            lx = -25000,
            ly = 15000,
            rx = 0,
            ry = 0,
        )
        val merged = touch.merge(physical)
        assertEquals(PadSnapshot.A or PadSnapshot.B or PadSnapshot.RB, merged.buttons)
        assertEquals(100, merged.lt)
        assertEquals(200, merged.rt)
        // Physical left stick overrides touch; neutral physical right stick keeps touch.
        assertEquals(-25000, merged.lx)
        assertEquals(15000, merged.ly)
        assertEquals(5000, merged.rx)
        assertEquals(4000, merged.ry)
    }

    private fun assertEquals(expected: Int, actual: Int, tolerance: Int) {
        assertTrue("$actual is not within $tolerance of $expected", kotlin.math.abs(expected - actual) <= tolerance)
    }
}
