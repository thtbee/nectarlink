// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

/** Why a change isn't made. */
internal enum class Kept {
    /** A page that moves the pointer keeps one Left click, as a tap or a button. */
    LEFT_CLICK,

    /** One page always shows. */
    ONE_PAGE,
}

/** What's always there, whatever someone changes or a saved file says. */
internal object PageRules {
    /** Why [pages] can't be, or null when they can. */
    fun broken(pages: List<ControlPage>): Kept? = when {
        pages.none { !it.hidden } -> Kept.ONE_PAGE
        pages.any(::lacksLeftClick) -> Kept.LEFT_CLICK
        else -> null
    }

    fun lacksLeftClick(page: ControlPage): Boolean {
        val movesPointer = when (page.surface) {
            Surface.TOUCHPAD -> page.pad.moves == Moves.POINTER
            Surface.AIR_MOUSE -> true
            else -> false
        }
        val leftClick = Act.Named(Actions.LEFT_CLICK)
        return movesPointer && page.does(PadGesture.TAP) != leftClick &&
            page.rows.none { row -> !row.withKeyboard && row.buttons.any { it.act == leftClick } }
    }

    /** [read] from storage, put right where it couldn't have been made here: too much, twice the same, nothing left. */
    fun mended(read: ControlPages): ControlPages {
        val pages = read.pages.distinctBy { it.id }.map(::mended).toMutableList()
        // The four standard pages can be hidden, never gone.
        for (kind in PageKind.entries) if (kind.standard && pages.none { it.id == kind.saved }) pages += PageKinds.fresh(kind)
        // By its ID too: a file made by hand can have any number of a standard kind.
        val (standard, own) = pages.partition { it.kind.standard && it.id == it.kind.saved }
        for (page in own.drop(ControlPages.MOST - standard.size)) pages -= page
        if (pages.all { it.hidden }) pages[0] = pages[0].copy(hidden = false)
        val first = (read.first as? OpensFirst.Page)?.takeIf { asked -> pages.any { it.id == asked.id && !it.hidden } }
        return read.copy(pages = pages, first = first ?: OpensFirst.LastUsed, screens = read.screens.mapValues { mended(it.value) })
    }

    private fun mended(page: ControlPage): ControlPage {
        val seen = HashSet<String>()
        val rows = page.rows.take(RowRoom.ROWS).map { mended(it, RowRoom.ROW, seen) }.filter { it.buttons.isNotEmpty() }
        val next = page.copy(
            rows = rows,
            pad = page.pad.copy(speed = page.pad.speed.takeIf { it.isFinite() }?.coerceIn(PadOptions.SPEEDS) ?: 1f),
            screen = if (page.surface == Surface.SCREEN) mended(page.screen ?: PageKinds.screen()) else null,
        )
        // A tap clicks again: the button that did is gone.
        return if (lacksLeftClick(next)) next.with(PadGesture.TAP, PadGesture.TAP.standard) else next
    }

    private fun mended(screen: ScreenButtons): ScreenButtons {
        val side = HashSet<String>()
        return screen.copy(
            bar = mended(screen.bar, RowRoom.KEPT, HashSet()),
            left = mended(screen.left, RowRoom.KEPT, side),
            right = mended(screen.right, RowRoom.KEPT, side),
            inMenu = screen.inMenu.filter { it in PageKinds.STANDARD_BAR }.distinct(),
        )
    }

    /** Each button once and no wider than there is, up to what the row takes. */
    private fun mended(row: ButtonRow, most: Int, seen: MutableSet<String>): ButtonRow {
        var room = most
        return row.copy(
            buttons = row.buttons.map { it.copy(width = it.width.coerceIn(1, 3)) }.filter { button ->
                (button.width <= room && seen.add(button.id)).also { if (it) room -= button.width }
            },
        )
    }
}
