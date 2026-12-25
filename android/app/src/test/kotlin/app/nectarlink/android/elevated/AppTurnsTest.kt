// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class AppTurnsTest {
    /** Runs [checks] rotation checks on a display of `start`, applying each turn; every size it had, in order. */
    private fun run(turns: AppTurns, start: Pair<Int, Int>, checks: List<Boolean>): List<Pair<Int, Int>> {
        var size = start
        val sizes = mutableListOf(size)
        for (sideways in checks) {
            val next = turns.next(size.first, size.second, sideways) ?: continue
            size = next
            sizes += size
        }
        return sizes
    }

    @Test
    fun aPortraitAppInAMaximizedWindowTurnsOnceAndStays() {
        // #1040: the PC maximized the window (a landscape display), the app
        // only runs upright, and Android went on saying the display was
        // turned after it had taken the app's shape. It flipped every check.
        val sizes = run(AppTurns(), 1920 to 1120, List(20) { true })
        assertEquals(listOf(1920 to 1120, 1120 to 1920), sizes)
    }

    @Test
    fun itSettlesWhenAndroidCatchesUpLate() {
        val turns = AppTurns()
        val checks = listOf(true, true, true, false, false)
        assertEquals(listOf(1920 to 1120, 1120 to 1920), run(turns, 1920 to 1120, checks))
    }

    @Test
    fun aLandscapeGameInAPortraitWindowStillTurns() {
        // #126.
        assertEquals(1920 to 1080, AppTurns().next(1080, 1920, sideways = true))
    }

    @Test
    fun anAppThatTurnsAgainLaterIsFollowed() {
        // A game's portrait menu after its landscape play: the display was
        // upright in between, so the turn back is the app's, not a stale one.
        val turns = AppTurns()
        val checks = listOf(true, false, false, true, false)
        assertEquals(listOf(1080 to 1920, 1920 to 1080, 1080 to 1920), run(turns, 1080 to 1920, checks))
    }

    @Test
    fun aNewSizeFromThePcTurnsOnceEvenBeforeTheDisplayWasUpright() {
        val turns = AppTurns()
        assertEquals(1120 to 1920, turns.next(1920, 1120, sideways = true))
        // Still turned, and the PC asks for a landscape size again (maximized once more).
        assertEquals(1100 to 1900, turns.next(1900, 1100, sideways = true))
        // Then nothing more until the display is upright.
        assertNull(turns.next(1100, 1900, sideways = true))
    }

    @Test
    fun anUprightOrSquareDisplayKeepsItsSize() {
        val turns = AppTurns()
        assertNull(turns.next(1080, 1920, sideways = false))
        assertNull(turns.next(1728, 1728, sideways = true))
    }
}
