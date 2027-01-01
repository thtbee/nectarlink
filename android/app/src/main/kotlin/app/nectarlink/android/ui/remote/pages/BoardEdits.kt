// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

/** Where a page's buttons are: in its rows, in the bar under the picture, or at the sides in full screen. */
internal enum class Board { ROWS, BAR, SIDES }

/** How much a row takes, in narrow buttons. */
internal object RowRoom {
    const val ROW = 6
    /** The bar wraps onto more lines by itself. */
    const val BAR = 24
    const val SIDE = 12
    /** The bar and the sides could hold any number before pages came: what's there stays. */
    const val KEPT = 64
    /** The most rows a page has. */
    const val ROWS = 8

    fun of(board: Board): Int = when (board) {
        Board.ROWS -> ROW
        Board.BAR -> BAR
        Board.SIDES -> SIDE
    }
}

/** The rows of [board]; the two sides are a row each, left first. */
internal fun ControlPage.rowsOf(board: Board): List<ButtonRow> = when (board) {
    Board.ROWS -> rows
    Board.BAR -> listOfNotNull(screen?.bar)
    Board.SIDES -> listOfNotNull(screen?.left, screen?.right)
}

/** With [next] as the rows of [board]. A row of the page that's empty goes; the bar and the sides stay. */
internal fun ControlPage.withRows(board: Board, next: List<ButtonRow>): ControlPage {
    if (board == Board.ROWS) return copy(rows = next.filter { it.buttons.isNotEmpty() })
    val was = screen ?: return this
    return when (board) {
        Board.BAR -> copy(screen = was.withBar(next.first()))
        else -> copy(screen = was.copy(left = next[0], right = next[1]))
    }
}

/** With [bar]; a standard button that left it waits in the ⋮, and one that came back doesn't. */
private fun ScreenButtons.withBar(bar: ButtonRow): ScreenButtons {
    fun names(row: ButtonRow) = row.buttons.mapNotNull { (it.act as? Act.Named)?.id }.toSet()
    val now = names(bar)
    val waiting = inMenu.toSet() + names(this.bar)
    return copy(bar = bar, inMenu = PageKinds.STANDARD_BAR.filter { it in waiting && it !in now })
}

/** Everything on the page that's a button. */
internal val ControlPage.buttons: List<PageButton>
    get() = (rows + listOfNotNull(screen?.bar, screen?.left, screen?.right)).flatMap { it.buttons }

/** An ID no button of the page has. */
internal fun ControlPage.freshButtonId(): String {
    val taken = buttons.mapTo(HashSet()) { it.id }
    return generateSequence(1) { it + 1 }.map { "b$it" }.first { it !in taken }
}

/** Where a button is: which row, and which place in it. */
internal data class Spot(val row: Int, val place: Int)

internal fun List<ButtonRow>.spotOf(id: String): Spot? {
    forEachIndexed { row, it ->
        val place = it.buttons.indexOfFirst { button -> button.id == id }
        if (place >= 0) return Spot(row, place)
    }
    return null
}

/**
 * Changes to the buttons of one [board]. Each gives the page with the change, or null when there's no
 * room for it.
 */
internal object BoardEdits {
    fun button(page: ControlPage, board: Board, id: String): PageButton? {
        val rows = page.rowsOf(board)
        return rows.spotOf(id)?.let { rows[it.row].buttons[it.place] }
    }

    /** Adds [button] where there's room, so the pad keeps its size; in a row of its own when there's none. */
    fun add(page: ControlPage, board: Board, button: PageButton): ControlPage? {
        val rows = page.rowsOf(board)
        val row = rowWithRoom(rows, board, button.width)
        if (row != null) return page.withRows(board, rows.mapAt(row) { it.copy(buttons = it.buttons + button) })
        if (board != Board.ROWS || rows.size >= RowRoom.ROWS) return null
        // Above the rows that only show with the keyboard.
        val at = rows.indexOfFirst { it.withKeyboard }.takeIf { it >= 0 } ?: rows.size
        return page.withRows(board, rows.take(at) + ButtonRow(listOf(button)) + rows.drop(at))
    }

    private fun rowWithRoom(rows: List<ButtonRow>, board: Board, width: Int): Int? {
        val most = RowRoom.of(board)
        fun fits(row: ButtonRow) = row.width + width <= most
        return when (board) {
            Board.BAR -> 0.takeIf { fits(rows[0]) }
            // The emptier side, the left one if they're the same.
            Board.SIDES -> rows.indices.filter { fits(rows[it]) }.minByOrNull { rows[it].width }
            Board.ROWS -> rows.indices.lastOrNull { fits(rows[it]) && isPlain(rows[it]) }
                ?: rows.indexOfFirst { !it.withKeyboard && fits(it) }.takeIf { it >= 0 && rows.size >= RowRoom.ROWS }
        }
    }

    /** A row of keys, always there: not the mouse's buttons, the slides' or something wide like Dictate. */
    private fun isPlain(row: ButtonRow): Boolean = !row.withKeyboard && row.size == RowSize.NORMAL &&
        row.buttons.all { (Actions.of(it.act)?.look ?: ButtonLook.KEY) == ButtonLook.KEY }

    fun remove(page: ControlPage, board: Board, id: String): ControlPage {
        val rows = page.rowsOf(board)
        val spot = rows.spotOf(id) ?: return page
        return page.withRows(board, rows.mapAt(spot.row) { it.without(spot.place) })
    }

    /** With [change] made to the button [id]; null when it gets too wide for its row. One that's over already can stay so. */
    fun change(page: ControlPage, board: Board, id: String, change: (PageButton) -> PageButton): ControlPage? {
        val rows = page.rowsOf(board)
        val spot = rows.spotOf(id) ?: return page
        val next = rows.mapAt(spot.row) { row -> row.copy(buttons = row.buttons.mapAt(spot.place, change)) }
        if (next[spot.row].width > maxOf(RowRoom.of(board), rows[spot.row].width)) return null
        return page.withRows(board, next)
    }

    /** With [change] made to the row the button [id] is in. */
    fun changeRow(page: ControlPage, board: Board, id: String, change: (ButtonRow) -> ButtonRow): ControlPage {
        val rows = page.rowsOf(board)
        val spot = rows.spotOf(id) ?: return page
        return page.withRows(board, rows.mapAt(spot.row, change))
    }

    /**
     * Moves the button [id] one place [later] or earlier: within its row, then on to the next row with
     * room, then to a new row at the end. A button alone in its row changes places with the next row.
     */
    fun step(page: ControlPage, board: Board, id: String, later: Boolean): ControlPage? {
        val rows = page.rowsOf(board)
        val spot = rows.spotOf(id) ?: return null
        val row = rows[spot.row]
        val button = row.buttons[spot.place]
        val by = if (later) 1 else -1
        if (spot.place + by in row.buttons.indices) {
            return page.withRows(board, rows.mapAt(spot.row) { it.copy(buttons = it.buttons.swapped(spot.place, spot.place + by)) })
        }
        if (board == Board.ROWS && row.buttons.size == 1) {
            return if (spot.row + by in rows.indices) page.withRows(board, rows.swapped(spot.row, spot.row + by)) else null
        }
        val to = generateSequence(spot.row + by) { it + by }.takeWhile { it in rows.indices }
            .firstOrNull { rows[it].width + button.width <= RowRoom.of(board) }
        if (to != null) {
            val next = rows.mapAt(spot.row) { it.without(spot.place) }
                .mapAt(to) { it.copy(buttons = if (later) listOf(button) + it.buttons else it.buttons + button) }
            return page.withRows(board, next)
        }
        if (board != Board.ROWS || rows.size >= RowRoom.ROWS) return null
        val left = rows.mapAt(spot.row) { it.without(spot.place) }
        val own = ButtonRow(listOf(button), withKeyboard = row.withKeyboard)
        return page.withRows(board, if (later) left + own else listOf(own) + left)
    }

    /** Puts the button [id] beside [target], [after] it or before; null when that row is full. */
    fun drop(page: ControlPage, board: Board, id: String, target: String, after: Boolean): ControlPage? {
        val rows = page.rowsOf(board)
        val from = rows.spotOf(id) ?: return page
        val onto = rows.spotOf(target) ?: return page
        if (id == target) return page
        val button = rows[from.row].buttons[from.place]
        if (from.row != onto.row && rows[onto.row].width + button.width > RowRoom.of(board)) return null
        val lifted = rows.mapAt(from.row) { it.without(from.place) }
        val at = lifted[onto.row].buttons.indexOfFirst { it.id == target } + if (after) 1 else 0
        return page.withRows(board, lifted.mapAt(onto.row) { it.copy(buttons = it.buttons.take(at) + button + it.buttons.drop(at)) })
    }

    /** Turns on [button], one that came turned off from a settings file, wherever on [page] it is. */
    fun turnOn(page: ControlPage, button: PageButton): ControlPage = Board.entries.fold(page) { so, board ->
        if (button(so, board, button.id)?.act != button.act) so
        else change(so, board, button.id) { it.copy(act = it.act.turned(off = false)) } ?: so
    }

    private fun ButtonRow.without(place: Int) = copy(buttons = buttons.filterIndexed { i, _ -> i != place })
}

internal fun <T> List<T>.mapAt(index: Int, change: (T) -> T): List<T> = mapIndexed { i, it -> if (i == index) change(it) else it }

internal fun <T> List<T>.swapped(a: Int, b: Int): List<T> = toMutableList().also {
    it[a] = this[b]
    it[b] = this[a]
}
