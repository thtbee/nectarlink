// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.kit

import app.nectarlink.android.ui.kit.BackMotion.Companion.FULL
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Where the pages of a back swipe are, on a page of 1000 x 2000 with a margin of 20 and 200 to the side. */
class BackMotionTest {
    private val motion = BackMotion(1000f, 2000f, margin = 20f, aside = 200f)

    private fun right(place: BackMotion.Place) = place.left + 1000f * place.scale

    @Test
    fun aSwipeStartsFromThePageAsItIs() {
        assertEquals(FULL, motion.leaving(0f, fromRight = false, dragY = 0f))
        assertEquals(FULL, motion.leaving(0f, fromRight = true, dragY = 500f))
    }

    @Test
    fun fromTheLeftItGoesToTheMarginAndFromTheRightItStaysInTheMiddle() {
        val fromLeft = motion.leaving(1f, fromRight = false, dragY = 0f)
        assertEquals(0.9f, fromLeft.scale, 0.001f)
        assertEquals(980f, right(fromLeft), 0.5f)
        for (edge in listOf(true, null)) {
            val place = motion.leaving(1f, edge, dragY = 0f)
            assertEquals("$edge", 50f, place.left, 0.5f)
            assertEquals("$edge", 950f, right(place), 0.5f)
        }
    }

    @Test
    fun itFollowsTheFingerUpAndDownAndStaysOffTheEdge() {
        val up = motion.leaving(1f, fromRight = false, dragY = -300f)
        val down = motion.leaving(1f, fromRight = false, dragY = 300f)
        assertTrue(up.top < 100f && down.top > 100f)
        assertEquals("as far either way", 100f - up.top, down.top - 100f, 0.001f)
        for (drag in listOf(1000f, 5000f)) assertEquals(20f, motion.leaving(1f, fromRight = false, dragY = -drag).top, 0.5f)
        // Hardly lifted yet, there's no room to go up or down.
        assertEquals(10f, motion.leaving(0.1f, fromRight = false, dragY = 900f).top, 0.5f)
    }

    @Test
    fun theLeavingPageIsWholeWhileHeldAndGoneSoonAfter() {
        assertEquals(1f, BackMotion.leavingAlpha(0f), 0f)
        assertEquals(0f, BackMotion.leavingAlpha(BackMotion.GONE_BY), 0.001f)
        assertEquals(0f, BackMotion.leavingAlpha(1f), 0f)
    }

    @Test
    fun aFlickThatHardlyMovedStillGetsAPush() {
        assertTrue(BackMotion.push(speed = 0f, progress = 0.02f) > 0f)
        assertEquals(0f, BackMotion.push(speed = 0f, progress = 0.8f), 0f)
        assertEquals("the other way isn't one", 0f, BackMotion.push(speed = -3f, progress = 0.8f), 0f)
        assertEquals(10f, BackMotion.push(speed = 500f, progress = 0.8f), 0f)
    }

    @Test
    fun aPageShrinksAroundItsMiddle() {
        val small = motion.shrunk(BackMotion.Place(100f, 200f, 0.8f), 0.5f)
        assertEquals(0.4f, small.scale, 0.001f)
        assertEquals(100f + 400f, small.left + 200f, 0.5f)
        assertEquals(200f + 800f, small.top + 400f, 0.5f)
    }
}
