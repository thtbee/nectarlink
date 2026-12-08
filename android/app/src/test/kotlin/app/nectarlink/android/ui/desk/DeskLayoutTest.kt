// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.desk

import kotlin.math.abs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Desk clock's rules (#1219): the burn-in drift, the tray's timing, Night's light sensor and the clock's size. */
class DeskLayoutTest {
    @Test
    fun theDriftStaysWithinItsBoundsAndCoversThemBothWays() {
        val path = (0L until DeskDrift.STEPS).map { DeskDrift.offset(it) }
        for ((x, y) in path) {
            assertTrue("x $x", abs(x) <= DeskDrift.X_DP)
            assertTrue("y $y", abs(y) <= DeskDrift.Y_DP)
        }
        // It uses all its room, so the digits really leave their pixels.
        assertEquals(DeskDrift.X_DP, path.maxOf { it.first })
        assertEquals(-DeskDrift.X_DP, path.minOf { it.first })
        assertEquals(DeskDrift.Y_DP, path.maxOf { it.second })
        assertEquals(-DeskDrift.Y_DP, path.minOf { it.second })
        // And doesn't sit still: no two minutes in a row in the same place.
        for (i in 0 until DeskDrift.STEPS) {
            assertTrue("step $i", path[i] != path[(i + 1) % DeskDrift.STEPS])
        }
    }

    @Test
    fun theDriftRepeatsEverySixteenMinutesFromAnyMinute() {
        val minute = 29_000_000L
        assertEquals(DeskDrift.offset(minute), DeskDrift.offset(minute + DeskDrift.STEPS))
        assertEquals(DeskDrift.offset(0), 0 to 0)
        // A clock before 1970 is odd, but still within bounds.
        val (x, y) = DeskDrift.offset(-5)
        assertTrue(abs(x) <= DeskDrift.X_DP && abs(y) <= DeskDrift.Y_DP)
    }

    @Test
    fun theTrayHidesSixSecondsAfterTheLastTouch() {
        assertEquals(6_000L, DeskTray.remaining(nowMs = 1_000L, lastTouchMs = 1_000L, holding = false))
        assertEquals(2_000L, DeskTray.remaining(nowMs = 5_000L, lastTouchMs = 1_000L, holding = false))
        assertEquals(0L, DeskTray.remaining(nowMs = 7_000L, lastTouchMs = 1_000L, holding = false))
        assertEquals(0L, DeskTray.remaining(nowMs = 60_000L, lastTouchMs = 1_000L, holding = false))
    }

    @Test
    fun theTrayStaysWhileSomethingIsHeld() {
        assertNull(DeskTray.remaining(nowMs = 60_000L, lastTouchMs = 1_000L, holding = true))
    }

    @Test
    fun nightFollowsTheRoomWithoutFlickeringAtTheEdge() {
        assertFalse(DeskNight.dark(wasDark = false, lux = 40f))
        assertTrue(DeskNight.dark(wasDark = false, lux = 2f))
        // Between the two levels it stays as it was.
        assertFalse(DeskNight.dark(wasDark = false, lux = 10f))
        assertTrue(DeskNight.dark(wasDark = true, lux = 10f))
        assertTrue(DeskNight.dark(wasDark = true, lux = DeskNight.LEAVE_LUX))
        assertFalse(DeskNight.dark(wasDark = true, lux = 30f))
        assertTrue(DeskNight.BRIGHTNESS < DeskNight.BRIGHTNESS_AWAKE)
    }

    private fun size(
        w: Float,
        h: Float,
        face: DeskStyle.Face = DeskStyle.Face.Sans,
        h12: Boolean = false,
        seconds: Boolean = false,
        landscape: Boolean = w > h,
        media: Boolean = false,
        stacked: Boolean = false,
    ) = DeskClockSize.dp(w, h, insetX = 48f, insetY = 64f, face, h12, seconds, landscape, media, stacked)

    @Test
    fun theTimeFitsTheWidthOfSmallAndBigPhones() {
        // A short phone is held to 17% of its height; a tall one fills its width.
        assertEquals(640f * 0.17f, size(360f, 640f), 0.01f)
        assertEquals((412f - 48f - 2 * DeskDrift.X_DP) / 2.45f, size(412f, 915f), 0.01f)
        // Both far bigger than the 84 sp clock before.
        assertTrue(size(360f, 640f) > 100f && size(412f, 915f) > 120f)
        for ((w, h) in listOf(360f to 640f, 412f to 915f)) {
            for (face in DeskStyle.Face.entries) {
                for (extra in listOf(false, true)) {
                    val dp = size(w, h, face, h12 = extra, seconds = extra)
                    val wide = mapOf(DeskStyle.Face.Sans to 2.45f, DeskStyle.Face.Serif to 2.1f, DeskStyle.Face.Mono to 2.85f)
                        .getValue(face) + if (extra) 1.1f else 0f
                    assertTrue("$face $w: ${dp * wide} wider than the room", dp * wide <= w - 48f - 2 * DeskDrift.X_DP + 0.01f)
                }
            }
        }
    }

    @Test
    fun amPmOrSecondsShrinkTheTimeSoItNeverWraps() {
        assertTrue(size(360f, 640f, h12 = true) < size(360f, 640f))
        assertTrue(size(360f, 640f, seconds = true, h12 = true) < size(360f, 640f, h12 = true))
        // Space Mono is the widest, so it's the smallest.
        assertTrue(size(360f, 640f, DeskStyle.Face.Mono) < size(360f, 640f, DeskStyle.Face.Sans))
    }

    @Test
    fun landscapeShrinksTheTimeBesideTheSongAndToTheHeight() {
        val alone = size(640f, 360f, DeskStyle.Face.Mono, h12 = true, seconds = true)
        val beside = size(640f, 360f, DeskStyle.Face.Mono, h12 = true, seconds = true, media = true)
        assertTrue(beside < alone)
        val roomy = size(640f, 360f)
        // Never taller than about 42% of the room.
        assertEquals((360f - 64f) * 0.42f, roomy, 0.01f)
    }

    @Test
    fun stackedDigitsAreBiggerInPortraitOnly() {
        assertTrue(size(360f, 640f, stacked = true) > size(360f, 640f))
        assertEquals(size(640f, 360f), size(640f, 360f, stacked = true), 0.01f)
    }

    @Test
    fun theStyleDefaultsAreTheDesignsAndTheThemePicksTheFace() {
        val style = DeskStyle()
        assertEquals(DeskStyle.Layout.Wide, style.layout)
        assertFalse(style.seconds)
        assertTrue(style.battery)
        assertTrue(style.autoNight)
        assertEquals(DeskStyle.Font.Theme, style.font)
        assertEquals(DeskStyle.Face.Sans, style.face(graphite = false))
        assertEquals(DeskStyle.Face.Serif, style.face(graphite = true))
        assertEquals(DeskStyle.Face.Mono, style.copy(font = DeskStyle.Font.Mono).face(graphite = true))
    }
}
