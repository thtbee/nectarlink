// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.widget

import kotlin.math.max
import kotlin.math.min

/**
 * How many of a widget's actions fit its size, and whether their names do, from the size in dp the
 * launcher gives (0 where it doesn't say) and the phone's text size. [standard]: the actions the
 * widget starts with, laid out as they always were at the usual text size.
 */
internal object WidgetFit {
    /** How many tiles each row has, and whether they show their names. */
    data class Tiles(val rows: List<Int>, val names: Boolean) {
        val count: Int get() = rows.sum()
    }

    /** From this height Quick actions has more than one row. */
    private const val GRID_MIN_HEIGHT_DP = 120

    /** Narrower than this, four tiles with names in a row are too small to tap. */
    private const val ROW_MIN_WIDTH_DP = 220

    /** Quick actions' gap between two tiles, in one row and in more. */
    const val ROW_GAP_DP = 6
    const val GRID_GAP_DP = 8
    private const val EDGE_DP = 16
    private const val MOST_ACROSS = 8
    private const val MOST_GRID = 4

    /**
     * What Quick actions shows of [actions] at this size. The four it starts with lose Ring first
     * where they don't all fit; the ones the user put in order lose the last.
     */
    fun shown(actions: List<WidgetAction>, width: Int, height: Int, standard: Boolean): List<WidgetAction> =
        if (standard && height < GRID_MIN_HEIGHT_DP && width in 1 until ROW_MIN_WIDTH_DP) actions - WidgetAction.RING else actions

    fun tiles(count: Int, width: Int, height: Int, fontScale: Float, standard: Boolean): Tiles {
        if (count <= 0) return Tiles(emptyList(), names = false)
        val text = max(1f, fontScale)
        if (height < GRID_MIN_HEIGHT_DP) {
            val fit = if (width <= 0) min(count, MOST_ACROSS) else min(count, across(width))
            if (standard && width in 1 until ROW_MIN_WIDTH_DP) return Tiles(listOf(fit), names = false)
            val tile = if (width <= 0) 0 else (width - EDGE_DP - ROW_GAP_DP * (fit - 1)) / fit
            val tall = if (height <= 0) 0 else height - EDGE_DP
            return Tiles(listOf(fit), named(tile, tall, text, narrowest = 46, asBefore = standard))
        }
        val least = if (standard) 2 else 1
        val cols = if (width <= 0) MOST_GRID else ((width - GRID_GAP_DP) / 51).coerceIn(least, MOST_GRID)
        val most = ((height - GRID_GAP_DP) / 56).coerceIn(1, MOST_GRID)
        var rows = min(most, if (count == 1 || (count <= 3 && count <= cols && width > height)) 1 else 2)
        while (rows < most && (count + rows - 1) / rows > cols) rows++
        val fit = min(count, rows * cols)
        val split = List(rows) { row -> fit / rows + if (row < fit % rows) 1 else 0 }.filter { it > 0 }
        val widest = split.max()
        val tile = if (width <= 0) 0 else (width - EDGE_DP - GRID_GAP_DP * (widest - 1)) / widest
        val tall = (height - EDGE_DP - GRID_GAP_DP * (split.size - 1)) / split.size
        return Tiles(split, named(tile, tall, text, narrowest = 40, asBefore = standard))
    }

    /** What PC at a glance has room for under the PC's name: tiles in one row. */
    fun glance(count: Int, width: Int, height: Int, fontScale: Float, standard: Boolean): Tiles {
        val fit = if (width <= 0) MOST_GRID else ((width - EDGE_DP) / 44).coerceIn(if (standard) 2 else 1, MOST_GRID)
        val shown = min(count, fit)
        if (shown <= 0) return Tiles(emptyList(), names = false)
        val text = max(1f, fontScale)
        val tile = if (width <= 0) 0 else (width - 24 - 8 * (shown - 1)) / shown
        val tall = if (height <= 0) 0 else max(1, height - GLANCE_REST_DP - (GLANCE_NAME_SP * text).toInt() - glanceState(height, text))
        return Tiles(listOf(shown), named(tile, tall, text, narrowest = 36, asBefore = standard))
    }

    /**
     * Whether PC at a glance has room for the line under the name beside its buttons: at the
     * usual text size always, with a larger one only where the buttons keep a finger's height.
     */
    fun glanceHasState(height: Int, fontScale: Float): Boolean = fontScale <= 1f || height <= 0 ||
        height >= GLANCE_REST_DP + ((GLANCE_NAME_SP + GLANCE_STATE_SP) * fontScale).toInt() + 44

    private fun glanceState(height: Int, text: Float): Int = if (glanceHasState(height, text)) (GLANCE_STATE_SP * text).toInt() else 0

    /** How many of Now playing's buttons fit; the three it starts with always do. */
    fun controls(count: Int, width: Int, standard: Boolean): Int =
        if (standard || width <= 0) count else min(count, ((width - EDGE_DP) / 48).coerceAtLeast(1))

    /** Quick actions in one row: how many tiles a finger can still tell apart. */
    private fun across(width: Int): Int = when {
        width < 84 -> 1
        width < 110 -> 2
        else -> ((width - 10) / 50).coerceAtMost(MOST_ACROSS)
    }

    /** Whether a tile [width] by [height] dp (0 unknown) has room for its name under its icon. */
    private fun named(width: Int, height: Int, text: Float, narrowest: Int, asBefore: Boolean): Boolean {
        if (asBefore && text <= 1f) return true
        // The icon, the gap and the tile's edges, then a line of 12sp text.
        return (width <= 0 || width >= narrowest * text) && (height <= 0 || height >= 38 + 16 * text)
    }

    /** PC at a glance without its texts and its buttons: its edges, the logo and the gaps. */
    private const val GLANCE_REST_DP = 82
    private const val GLANCE_NAME_SP = 24
    private const val GLANCE_STATE_SP = 20
}
