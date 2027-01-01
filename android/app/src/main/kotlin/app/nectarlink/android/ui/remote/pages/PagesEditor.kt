// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

/** What a change came to. */
internal sealed interface Changed {
    data object Yes : Changed

    /** It's as it was. */
    data object No : Changed

    /** Not made, because something always stays. */
    data class Not(val why: Kept) : Changed
}

/**
 * The pages while someone edits them, as the PC [pc] has them: every change is checked against what
 * always stays, saved at once with [save], and can be undone.
 */
internal class PagesEditor(all: ControlPages, val pc: String, private val save: (ControlPages) -> Unit) {
    /** What's saved: every PC's. */
    var all: ControlPages = all
        private set

    /** The same with this PC's own Screen buttons. */
    val pages: ControlPages get() = all.on(pc)

    private val before = ArrayDeque<ControlPages>()

    val canUndo: Boolean get() = before.isNotEmpty()

    /** Makes [change], or doesn't when it takes away what always stays. */
    fun change(change: (ControlPages) -> ControlPages): Changed {
        val now = pages
        val next = change(now)
        PageRules.broken(next.pages)?.let { return Changed.Not(it) }
        val tidy = next.copy(first = openingOf(next))
        if (tidy == now) return Changed.No
        put(all.withPagesOf(pc, tidy.pages).copy(first = tidy.first))
        return Changed.Yes
    }

    /** [change] to the page [id]. */
    fun changePage(id: String, change: (ControlPage) -> ControlPage): Changed =
        change { all -> all.copy(pages = all.pages.map { if (it.id == id) change(it) else it }) }

    fun undo() {
        all = before.removeLastOrNull() ?: return
        save(all)
    }

    /** A new round of editing: what was changed before it stays. */
    fun start() = before.clear()

    /** Everything as it came, also for the PCs whose Screen buttons were their own. */
    fun putAllBack() = put(PageKinds.standard())

    private fun put(next: ControlPages) {
        if (next == all) return
        before.addLast(all)
        if (before.size > MOST_UNDO) before.removeFirst()
        all = next
        save(all)
    }

    /** A page that opens first has to show. */
    private fun openingOf(pages: ControlPages): OpensFirst =
        (pages.first as? OpensFirst.Page)?.takeIf { first -> pages.shown.any { it.id == first.id } } ?: OpensFirst.LastUsed

    private companion object {
        const val MOST_UNDO = 50
    }
}

/** Changes to the list of pages. */
internal object PageListEdits {
    /** Adds a ready page of [kind] at the end; null when there are as many as there can be. */
    fun add(pages: ControlPages, kind: PageKind, named: (Int) -> String?): Pair<ControlPages, String>? {
        if (pages.pages.size >= ControlPages.MOST) return null
        val taken = pages.pages.mapTo(HashSet()) { it.id }
        val id = generateSequence(1) { it + 1 }.map { "own_$it" }.first { it !in taken }
        return pages.copy(pages = pages.pages + PageKinds.fresh(kind, id, named)) to id
    }

    fun move(pages: ControlPages, id: String, later: Boolean): ControlPages {
        val at = pages.pages.indexOfFirst { it.id == id }
        val to = at + if (later) 1 else -1
        return if (at < 0 || to !in pages.pages.indices) pages else pages.copy(pages = pages.pages.swapped(at, to))
    }

    fun setHidden(pages: ControlPages, id: String, hidden: Boolean): ControlPages =
        pages.copy(pages = pages.pages.map { if (it.id == id) it.copy(hidden = hidden) else it })

    /** Without the page [id], unless it's one of the four standard ones: those can be hidden. */
    fun delete(pages: ControlPages, id: String): ControlPages =
        pages.copy(pages = pages.pages.filter { it.id != id || it.kind.standard })

    /** The page [id] as it came, hidden or not as it is now. */
    fun putBack(pages: ControlPages, id: String, named: (Int) -> String?): ControlPages =
        pages.copy(pages = pages.pages.map { if (it.id == id) PageKinds.fresh(it.kind, it.id, named).copy(hidden = it.hidden) else it })

    /** The gestures of the page [id] on every other touchpad page whose finger moves the same. */
    fun copyGestures(pages: ControlPages, id: String): ControlPages {
        val from = pages.page(id) ?: return pages
        return pages.copy(pages = pages.pages.map { if (it != from && sharesGestures(from, it)) it.copy(gestures = from.gestures) else it })
    }

    fun sharesGestures(a: ControlPage, b: ControlPage): Boolean =
        a.surface == Surface.TOUCHPAD && b.surface == Surface.TOUCHPAD && a.pad.moves == b.pad.moves
}
