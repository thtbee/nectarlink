// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.widget

import android.content.Context
import android.os.Bundle
import android.view.View
import android.widget.RemoteViews
import app.nectarlink.android.R
import app.nectarlink.android.core.CoreState

/**
 * Quick actions: send the clipboard or files, ring the PC, open its power
 * menu, or whatever the user picks. A row at 4×1, a grid of tiles once it's
 * two cells tall, as many as fit ([WidgetFit]).
 */
class ActionsWidgetProvider : BloomWidget() {

    override fun render(context: Context, id: Int, options: Bundle, state: CoreState?, config: WidgetConfig): RemoteViews {
        val views = RemoteViews(context.packageName, R.layout.widget_actions)
        val paint = WidgetPaint.of(context, config.look, state?.activeMediaColor)
        paint.card(views)
        if (Widgets.pcIsGone(context, id, state)) {
            views.setViewVisibility(R.id.act_rows, View.GONE)
            views.setViewVisibility(R.id.act_gone, View.VISIBLE)
            paint.text(views, R.id.act_gone, WidgetPalette::onSurface)
            views.setTextViewText(R.id.act_gone, "${context.getString(R.string.widget_pc_gone)}\n${context.getString(R.string.widget_choose_pc)}")
            views.setOnClickPendingIntent(R.id.act_root, Widgets.pcPicker(context, id))
            return views
        }

        val width = Widgets.widthDp(options)
        val height = Widgets.heightDp(options)
        val standard = config.actions == null
        val actions = WidgetFit.shown(config.actionsOf(WidgetKind.ACTIONS), width, height, standard)
        val tiles = WidgetFit.tiles(actions.size, width, height, Widgets.fontScale(context), standard)

        // Half the gap on every side of a tile, so it's the same from either side.
        val half = Widgets.px(context, if (tiles.rows.size > 1) WidgetFit.GRID_GAP_DP else WidgetFit.ROW_GAP_DP) / 2
        val edge = Widgets.px(context, EDGE_DP) - half
        views.setViewPadding(R.id.act_rows, edge, edge, edge, edge)
        views.removeAllViews(R.id.act_rows)
        val pc = Widgets.pcFor(context, id, state)
        var next = 0
        for (count in tiles.rows) {
            val row = RemoteViews(context.packageName, R.layout.widget_tile_row)
            repeat(count) {
                val tile = WidgetTiles.tile(
                    context, id, actions[next], pc, paint,
                    named = tiles.names, accent = next == 0, halfGap = half, halfGapDown = half,
                )
                row.addView(R.id.tile_row, tile)
                next++
            }
            views.addView(R.id.act_rows, row)
        }
        return views
    }

    private companion object {
        const val EDGE_DP = 8
    }
}
