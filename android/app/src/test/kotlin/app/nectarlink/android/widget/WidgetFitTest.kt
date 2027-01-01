// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.widget

import app.nectarlink.android.widget.WidgetAction.CLIPBOARD
import app.nectarlink.android.widget.WidgetAction.FILES
import app.nectarlink.android.widget.WidgetAction.POWER
import app.nectarlink.android.widget.WidgetAction.RING
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** What of a widget's actions shows at which size (#1442). */
class WidgetFitTest {
    private val four = listOf(CLIPBOARD, FILES, RING, POWER)

    private fun standard(width: Int, height: Int): Pair<List<WidgetAction>, WidgetFit.Tiles> {
        val shown = WidgetFit.shown(four, width, height, standard = true)
        val tiles = WidgetFit.tiles(shown.size, width, height, fontScale = 1f, standard = true)
        return shown.take(tiles.count) to tiles
    }

    /** The sizes and the looks Quick actions had before its actions could be picked. */
    @Test
    fun aWidgetNobodyChangedLooksAsItDid() {
        assertEquals(listOf(CLIPBOARD, FILES) to WidgetFit.Tiles(listOf(2), names = false), standard(110, 60))
        assertEquals(listOf(CLIPBOARD, FILES) to WidgetFit.Tiles(listOf(2), names = false), standard(159, 60))
        assertEquals(listOf(CLIPBOARD, FILES, POWER) to WidgetFit.Tiles(listOf(3), names = false), standard(160, 60))
        assertEquals(listOf(CLIPBOARD, FILES, POWER) to WidgetFit.Tiles(listOf(3), names = false), standard(219, 60))
        assertEquals(four to WidgetFit.Tiles(listOf(4), names = true), standard(220, 60))
        assertEquals(four to WidgetFit.Tiles(listOf(4), names = true), standard(320, 60))
        assertEquals("a launcher that doesn't say", four to WidgetFit.Tiles(listOf(4), names = true), standard(0, 0))
        assertEquals(four to WidgetFit.Tiles(listOf(2, 2), names = true), standard(110, 120))
        assertEquals(four to WidgetFit.Tiles(listOf(2, 2), names = true), standard(320, 200))
    }

    @Test
    fun pickedOnesKeepTheirOrderAndLoseTheLastWhereTheyDontFit() {
        val picked = listOf(RING, POWER, CLIPBOARD)
        assertEquals(picked, WidgetFit.shown(picked, 160, 60, standard = false))
        assertEquals(2, WidgetFit.tiles(3, 110, 60, 1f, standard = false).count)
        assertEquals("one cell shows one", 1, WidgetFit.tiles(3, 57, 60, 1f, standard = false).count)
        assertEquals(6, WidgetFit.tiles(19, 320, 60, 1f, standard = false).count)
    }

    @Test
    fun moreActionsTakeMoreRows() {
        assertEquals(listOf(3, 3), WidgetFit.tiles(6, 320, 200, 1f, standard = false).rows)
        assertEquals(listOf(3, 2), WidgetFit.tiles(5, 320, 200, 1f, standard = false).rows)
        assertEquals(listOf(2, 2, 2), WidgetFit.tiles(6, 110, 200, 1f, standard = false).rows)
        assertEquals("one stays one", listOf(1), WidgetFit.tiles(1, 160, 200, 1f, standard = false).rows)
        assertEquals(16, WidgetFit.tiles(19, 320, 420, 1f, standard = false).count)
        assertEquals(0, WidgetFit.tiles(0, 320, 200, 1f, standard = false).count)
    }

    /** Every tile keeps a size a finger can hit, and a name only with the room for it. */
    @Test
    fun noTileIsTooSmall() {
        for (count in 1..19) for (width in 57..420 step 7) for (height in 50..420 step 7) for (scale in listOf(0.85f, 1f, 1.3f, 2f)) {
            val tiles = WidgetFit.tiles(count, width, height, scale, standard = false)
            val gap = if (tiles.rows.size > 1 || height >= 120) 8 else 6
            val widest = tiles.rows.max()
            val tile = (width - 16 - gap * (widest - 1)) / widest
            val tall = (height - 16 - gap * (tiles.rows.size - 1)) / tiles.rows.size
            val at = "$count at ${width}x$height, text $scale: $tiles"
            assertTrue(at, tiles.count in 1..count)
            assertTrue(at, tile >= 28)
            if (tiles.names) assertTrue(at, tall >= 38 + 16 * maxOf(1f, scale) && tile >= 40 * maxOf(1f, scale) - 1)
        }
    }

    @Test
    fun largeTextLeavesTheIconsWhereNamesWouldBeCut() {
        assertTrue(WidgetFit.tiles(4, 320, 72, 1f, standard = true).names)
        assertFalse(WidgetFit.tiles(4, 320, 72, 1.5f, standard = true).names)
        assertTrue(WidgetFit.tiles(4, 320, 200, 1.5f, standard = true).names)
        assertFalse(WidgetFit.tiles(4, 110, 200, 1.5f, standard = true).names)
    }

    @Test
    fun theGlanceKeepsItsButtonsBeforeItsLineWithLargeText() {
        assertTrue("as it was at the usual text size", WidgetFit.glanceHasState(120, 1f))
        assertFalse(WidgetFit.glanceHasState(170, 1.5f))
        assertTrue(WidgetFit.glanceHasState(220, 1.5f))
        assertEquals(WidgetFit.Tiles(listOf(2), names = true), WidgetFit.glance(2, 110, 150, 1f, standard = true))
        assertEquals(4, WidgetFit.glance(9, 320, 200, 1f, standard = false).count)
        assertEquals(2, WidgetFit.glance(9, 110, 200, 1f, standard = false).count)
    }

    @Test
    fun nowPlayingKeepsItsThree() {
        assertEquals(3, WidgetFit.controls(3, 150, standard = true))
        assertEquals(6, WidgetFit.controls(6, 320, standard = false))
        assertEquals(3, WidgetFit.controls(6, 200, standard = false))
    }
}
