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
 * Unlock PC in one tap (#1341), 1×1. It unlocks the only PC, or the one
 * picked for it; with several and none picked, the first tap asks which.
 * The PC still asks this phone for the fingerprint every time.
 */
class UnlockWidgetProvider : BloomWidget() {

    override fun render(context: Context, id: Int, options: Bundle, state: CoreState?, config: WidgetConfig): RemoteViews {
        val views = RemoteViews(context.packageName, R.layout.widget_unlock)
        val paint = WidgetPaint.of(context, config.look, state?.activeMediaColor)
        paint.card(views)
        paint.picture(views, R.id.unlock_fill, WidgetPalette::primaryContainer)
        paint.picture(views, R.id.unlock_icon, WidgetPalette::onPrimaryContainer)
        paint.text(views, R.id.unlock_label, WidgetPalette::onPrimaryContainer)
        // Large text on a small tile: the lock alone, rather than half a word. It still says what it is.
        val text = Widgets.fontScale(context)
        val height = Widgets.heightDp(options)
        val named = text <= 1f || height <= 0 || height >= LABEL_ABOVE_DP + LABEL_SP * text
        views.setViewVisibility(R.id.unlock_label, if (named) View.VISIBLE else View.GONE)
        val pcs = Widgets.pcs(state)
        val label = context.getString(R.string.action_unlock_pc)
        when (val target = UnlockWidget.target(pcs, Widgets.pickedPc(context, id))) {
            UnlockTarget.Pair -> {
                views.setTextViewText(R.id.unlock_label, label)
                views.fade(R.id.unlock_tile, DIM)
                views.setOnClickPendingIntent(R.id.unlock_tile, Widgets.openApp(context))
                views.setContentDescription(R.id.unlock_tile, "$label. ${context.getString(R.string.widget_pc_tap_to_pair)}")
            }
            UnlockTarget.Choose -> {
                val choose = context.getString(R.string.widget_choose_pc)
                val gone = Widgets.pcIsGone(context, id, state)
                views.setTextViewText(R.id.unlock_label, if (gone) choose else label)
                views.fade(R.id.unlock_tile, 1f)
                views.setOnClickPendingIntent(R.id.unlock_tile, Widgets.pcPicker(context, id, thenUnlock = true))
                val why = if (gone) context.getString(R.string.widget_pc_gone) else label
                views.setContentDescription(R.id.unlock_tile, "$why. $choose")
            }
            is UnlockTarget.Pc -> {
                val pc = target.pc
                val name = pc.name.ifBlank { context.getString(R.string.your_pc) }
                // With several PCs it says which one it unlocks.
                views.setTextViewText(R.id.unlock_label, if (pcs.size > 1) name else label)
                // Dimmed while it can't unlock; a tap still says why.
                views.fade(R.id.unlock_tile, if (UnlockWidget.blocked(pc) == null) 1f else DIM)
                views.setOnClickPendingIntent(R.id.unlock_tile, Widgets.action(context, PcWidgetProvider.ACTION_UNLOCK_PC, pc.id))
                views.setContentDescription(R.id.unlock_tile, context.getString(R.string.widget_unlock_pc_named, name))
            }
        }
        return views
    }

    private companion object {
        const val DIM = 0.38f

        /** The tile's edges, the lock and the gap under it, and the label's line. */
        const val LABEL_ABOVE_DP = 48
        const val LABEL_SP = 15
    }
}
