// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.remote

import app.nectarlink.android.ui.remote.ScreenSwipeMath as M
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs

class ScreenSwipeMathTest {
    private val width = 1000f
    private val density = 2.5f
    private val slop = 20f

    @Test
    fun aThirdFingerCountsOnlyEarlyBeforeScrollOrADrag() {
        assertTrue(M.thirdFingerCounts(elapsedMs = 120, twoFingerUndecided = true, dragStarted = false))
        assertTrue(M.thirdFingerCounts(elapsedMs = 250, twoFingerUndecided = true, dragStarted = false))
        assertFalse("too late", M.thirdFingerCounts(elapsedMs = 251, twoFingerUndecided = true, dragStarted = false))
        assertFalse("already scrolling", M.thirdFingerCounts(elapsedMs = 100, twoFingerUndecided = false, dragStarted = false))
        assertFalse("dragging a window", M.thirdFingerCounts(elapsedMs = 100, twoFingerUndecided = true, dragStarted = true))
    }

    @Test
    fun theDirectionIsReadAfterTwoSlopsAndHasToBeClearlySideways() {
        assertEquals(ThreeFingerKind.Undecided, M.lock(dx = 39f, dy = 0f, touchSlop = slop))
        assertEquals(ThreeFingerKind.Sideways, M.lock(dx = -41f, dy = 0f, touchSlop = slop))
        assertEquals(ThreeFingerKind.Sideways, M.lock(dx = 50f, dy = 24f, touchSlop = slop))
        // Twice as wide as tall isn't enough: it has to be more.
        assertEquals(ThreeFingerKind.Other, M.lock(dx = 50f, dy = 25f, touchSlop = slop))
        // Downwards is a phone maker's screenshot gesture: nothing.
        assertEquals(ThreeFingerKind.Other, M.lock(dx = 5f, dy = 60f, touchSlop = slop))
    }

    @Test
    fun swipingLeftLeadsToTheNextScreen() {
        assertEquals(1, M.direction(-10f))
        assertEquals(-1, M.direction(10f))
        assertEquals(0, M.direction(0f))
        assertEquals(2, M.target(index = 1, direction = 1, count = 3))
        assertEquals(0, M.target(index = 1, direction = -1, count = 3))
        assertNull("no wrap-around", M.target(index = 2, direction = 1, count = 3))
        assertNull(M.target(index = 0, direction = -1, count = 3))
        assertNull(M.target(index = 0, direction = 0, count = 3))
    }

    @Test
    fun theEndsGiveALittleAndStop() {
        // A screen on that side: the picture follows the fingers 1:1.
        assertEquals(-300f, M.dragOffset(raw = -300f, width = width, index = 0, count = 2), 0.001f)
        // No screen past the last one: it resists.
        val pulled = M.dragOffset(raw = -300f, width = width, index = 1, count = 2)
        assertTrue("resists: $pulled", pulled < 0f && abs(pulled) < 300f * 0.5f)
        val far = M.dragOffset(raw = -100_000f, width = width, index = 1, count = 2)
        assertTrue("capped at 15%: $far", abs(far) <= width * 0.15f + 0.01f)
        val small = M.rubberBand(10f, width)
        assertEquals("starts at about 0.3x", 3f, small, 0.1f)
        assertEquals(0f, M.rubberBand(0f, width), 0f)
    }

    @Test
    fun aQuarterOfTheWidthSwitches() {
        assertEquals(1, M.commit(-250f, 0f, width, density, index = 0, count = 3))
        assertEquals(-1, M.commit(250f, 0f, width, density, index = 1, count = 3))
        assertEquals(0, M.commit(-249f, 0f, width, density, index = 0, count = 3))
        assertTrue(M.crossed(-250f, width, index = 0, count = 3))
        assertFalse(M.crossed(-249f, width, index = 0, count = 3))
        assertFalse("nothing past the last", M.crossed(-400f, width, index = 2, count = 3))
        assertEquals("nothing past the last", 0, M.commit(-400f, -5_000f, width, density, index = 2, count = 3))
    }

    @Test
    fun aQuickFlickSwitchesAndAFlickBackCancels() {
        val fast = 600f * density
        val travel = 48f * density
        assertEquals(1, M.commit(-travel, -fast, width, density, index = 0, count = 2))
        assertEquals("too short", 0, M.commit(-travel + 1f, -fast, width, density, index = 0, count = 2))
        assertEquals("too slow", 0, M.commit(-travel, -400f * density, width, density, index = 0, count = 2))
        assertEquals("back the other way", 0, M.commit(-travel, fast, width, density, index = 0, count = 2))
        assertEquals("a flick back beats the distance", 0, M.commit(-400f, fast, width, density, index = 0, count = 2))
        assertEquals("slow drift back keeps it", 1, M.commit(-400f, 100f, width, density, index = 0, count = 2))
    }

    @Test
    fun thePictureShrinksOverTheFirstThirtyPercent() {
        assertEquals(1f, M.scale(M.progress(0f, width)), 0.0001f)
        assertEquals(0.97f, M.scale(M.progress(150f, width)), 0.0001f)
        assertEquals(0.94f, M.scale(M.progress(300f, width)), 0.0001f)
        assertEquals(0.94f, M.scale(M.progress(-900f, width)), 0.0001f)
    }

    @Test
    fun aSwitchKeepsThePagesWhereTheyAre() {
        val anchor = 1000f
        val neighbour = 800f
        val gap = 40f
        val before = -250f
        val d = M.restDistance(before, anchor, neighbour, gap)
        val s = M.scale(M.progress(d, width))
        val apart = M.spacing(anchor, neighbour, s, gap)
        // The neighbour becomes the page at rest; its offset is where it was.
        val after = before + apart
        val dAfter = M.restDistance(after, neighbour, anchor, gap)
        val sAfter = M.scale(M.progress(dAfter, width))
        assertTrue("shrink stays within 1.5%: $s vs $sAfter", abs(s - sAfter) < 0.015f)
        // Nothing beside it: the distance is the offset.
        assertEquals(120f, M.restDistance(-120f, anchor, null, gap), 0f)
        assertEquals(1000f * 0.94f + gap, M.spacing(1000f, 1000f, 0.94f, gap), 0.001f)
    }

    @Test
    fun pillShapesFollowEachScreensShape() {
        assertEquals(14.22f, M.shapeWidthDp(2560, 1440), 0.01f)
        assertEquals("ultrawide stops at 16", 16f, M.shapeWidthDp(3440, 1440), 0f)
        assertEquals("portrait stops at 6", 6f, M.shapeWidthDp(1080, 1920), 0f)
        assertEquals(8f, M.shapeWidthDp(1000, 1000), 0f)
        assertEquals("unknown size reads as 16:9", 14.22f, M.shapeWidthDp(0, 0), 0.01f)
    }

    private data class Screen(val id: Int, val primary: Boolean)

    @Test
    fun withNoScreenChosenTheMainOneIsShown() {
        val screens = listOf(Screen(7, false), Screen(3, true), Screen(9, false))
        assertEquals(1, M.currentIndex(screens, null, { it.id }, { it.primary }))
        assertEquals(2, M.currentIndex(screens, 9, { it.id }, { it.primary }))
        assertEquals("a screen that's gone", 0, M.currentIndex(screens, 42, { it.id }, { it.primary }))
        assertEquals(0, M.currentIndex(listOf(Screen(1, false)), null, { it.id }, { it.primary }))
        assertEquals(0, M.currentIndex(emptyList<Screen>(), null, { it.id }, { it.primary }))
    }

    @Test
    fun quickSwipesAskOnceForWhereTheyEnd() {
        assertEquals(2, M.switchRequest(shown = 2, streaming = 0))
        assertNull("1, 2 and back to 1", M.switchRequest(shown = 0, streaming = 0))
    }

    @Test
    fun theOldScreensPacketsAreDropped() {
        assertTrue("no switch", M.freshPacket(configSeq = 3, since = -1, waitedMs = 0))
        assertFalse("from before the switch", M.freshPacket(configSeq = 3, since = 3, waitedMs = 100))
        assertTrue("from the new screen", M.freshPacket(configSeq = 4, since = 3, waitedMs = 100))
        assertTrue("the PC sent no new format", M.freshPacket(configSeq = 3, since = 3, waitedMs = M.STALE_GATE_MS))
    }

    @Test
    fun aSecondSwitchWaitsPastTheFirstSwitchsFormat() {
        assertEquals("the first switch", 5L, M.gateSince(currentSeq = 5, previous = -1))
        // The first switch's format (6) hasn't come: the second one waits for 7.
        assertEquals(6L, M.gateSince(currentSeq = 5, previous = 5))
        assertFalse(M.freshPacket(configSeq = 6, since = 6, waitedMs = 100))
        assertTrue(M.freshPacket(configSeq = 7, since = 6, waitedMs = 100))
        // It came already: only newer ones count.
        assertEquals(8L, M.gateSince(currentSeq = 8, previous = 5))
    }
}
