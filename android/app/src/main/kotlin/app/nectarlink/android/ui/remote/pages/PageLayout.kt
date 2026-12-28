// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

/** Which rows of a page show in the room there is, and where. Heights are in dp. */
internal data class PageLayout(
    val rows: List<ButtonRow>,
    /** The buttons are beside the pad rather than above or below it. */
    val beside: Boolean = false,
    /** They scroll: there are more than fit. */
    val scrolls: Boolean = false,
) {
    companion object {
        /** The least the pad gets of a page as it came, with the mouse's buttons and the gaps. */
        private const val PAD = 188

        /** The least it gets of a page someone made. */
        private const val PAD_LEAST = 120

        /** Buttons go beside the pad from this width. */
        private const val BESIDE_FROM = 600

        /** And on a page of one's own always from this one: a tablet. */
        private const val WIDE = 840

        /**
         * The layout of [page] in [width] by [height]. [keyboard]: the phone's keyboard or its field is
         * open. [padOnly]: the pad with its first row alone, as the Touchpad is on its side.
         */
        fun of(page: ControlPage, width: Int, height: Int, keyboard: Boolean, padOnly: Boolean): PageLayout {
            val rows = page.rows.filter { keyboard || !it.withKeyboard }
            if (padOnly) return PageLayout(rows.take(1))
            val asItCame = PageKinds.untouched(page)
            // While typing they scroll above the keyboard, and the other pages gave their pad what was left.
            if (keyboard || (asItCame && page.surface != Surface.TOUCHPAD)) return PageLayout(rows)
            if (asItCame) return PageLayout(rows.take(fitting(rows, height - PAD)))
            // Without a pad they share the height, down to a finger's.
            if (page.surface == Surface.NONE) return PageLayout(rows, scrolls = rows.size * (RowSize.NORMAL.height + 10) > height)
            val fits = rows.sumOf(::heightOf) + PAD_LEAST <= height
            val beside = beside(page, width, fits)
            return PageLayout(rows, beside, scrolls = if (beside) rows.sumOf(::heightOf) > height else !fits)
        }

        /** Whether [page] has its buttons beside the pad while it's edited: all of them show then, also on one as it came. */
        fun besideWhileEditing(page: ControlPage, width: Int, height: Int): Boolean =
            page.surface != Surface.NONE && beside(page, width, fits = page.rows.sumOf(::heightOf) + PAD_LEAST <= height)

        private fun beside(page: ControlPage, width: Int, fits: Boolean): Boolean =
            (!fits && width >= BESIDE_FROM) || (!page.kind.standard && width >= WIDE)

        /** How many of [rows] show in [room]: the first always, and rows of keys all or none. */
        private fun fitting(rows: List<ButtonRow>, room: Int): Int {
            var left = room - (rows.firstOrNull()?.let(::heightOf) ?: return 0)
            var count = 1
            while (count < rows.size) {
                val together = if (rows[count].isKeys) rows.drop(count).takeWhile { it.isKeys } else listOf(rows[count])
                left -= together.sumOf(::heightOf)
                if (left < 0) break
                count += together.size
            }
            return count
        }

        /** A row with the gap that comes with it. */
        private fun heightOf(row: ButtonRow): Int = when {
            row.isWide -> 56
            row.isKeys -> 55
            else -> row.size.height + 10
        }
    }
}

/** Dictate or Keep aiming alone in its row: the whole bar with its words, not only a button. */
internal val ButtonRow.isWide: Boolean
    get() = buttons.singleOrNull()?.let { it.name == null && it.act in WIDE_ACTS } == true

private val WIDE_ACTS = listOf(Act.Named("dictate"), Act.Named("keep_aiming"))

/** Only keys: rows of them sit closer together. */
internal val ButtonRow.isKeys: Boolean
    get() = size == RowSize.NORMAL && buttons.all { lookOf(it) == ButtonLook.KEY }

internal fun lookOf(button: PageButton): ButtonLook = Actions.of(button.act)?.look ?: ButtonLook.KEY
