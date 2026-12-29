// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.random.Random

/** Adding, moving and changing buttons, and what always stays. */
class PagesEditingTest {
    private val touchpad = PageKinds.fresh(PageKind.TOUCHPAD)
    private fun named(id: String, width: Int = 1) = PageButton(id, Act.Named(id), width)
    private fun ids(page: ControlPage, board: Board = Board.ROWS) = page.rowsOf(board).map { row -> row.buttons.map { it.id } }

    private var saved: ControlPages? = null
    private var saves = 0
    private fun editor(pages: ControlPages = PageKinds.standard(), pc: String = "pc") = PagesEditor(pages, pc) {
        saved = it
        saves++
    }

    @Test
    fun `F5 lands beside Win, so the touchpad keeps its size`() {
        val page = checkNotNull(BoardEdits.add(touchpad, Board.ROWS, named("refresh")))
        assertEquals(touchpad.rows.size, page.rows.size)
        assertEquals(listOf("ctrl", "alt", "shift", "win", "refresh"), ids(page)[2])
    }

    @Test
    fun `with no room a button gets a row of its own, above the ones for the keyboard`() {
        var page = touchpad
        repeat(3) { page = checkNotNull(BoardEdits.add(page, Board.ROWS, named("f$it"))) }
        assertEquals(6, page.rows.size)
        assertEquals(listOf("f2"), ids(page)[4])
        assertTrue(page.rows[5].withKeyboard)
        // Until there's no room for one more row or button.
        var count = 0
        while (true) page = BoardEdits.add(page, Board.ROWS, named("more${count++}")) ?: break
        assertEquals(RowRoom.ROWS, page.rows.size)
        assertTrue(page.rows.all { it.width <= RowRoom.ROW })
    }

    @Test
    fun `later and earlier go through every place and back`() {
        var page = touchpad
        val seen = mutableListOf(ids(page))
        while (true) {
            page = BoardEdits.step(page, Board.ROWS, "left_click", later = true) ?: break
            seen += ids(page)
            assertTrue("it ends", seen.size < 100)
        }
        assertEquals("left_click", ids(page).last().last())
        assertEquals("nowhere twice", seen.size, seen.toSet().size)
        while (true) page = BoardEdits.step(page, Board.ROWS, "left_click", later = false) ?: break
        assertEquals("left_click", ids(page).first().first())
        assertEquals(touchpad.buttons.map { it.id }.toSet(), page.buttons.map { it.id }.toSet())
    }

    @Test
    fun `a button dropped beside another goes there, unless that row is full`() {
        val page = checkNotNull(BoardEdits.drop(touchpad, Board.ROWS, "home", "alt", after = false))
        assertEquals(listOf("ctrl", "home", "alt", "shift", "win"), ids(page)[2])
        assertNull(BoardEdits.drop(touchpad, Board.ROWS, "home", "tab", after = true))
        // Within its own row there's always room.
        assertEquals(listOf("tab", "left", "up", "down", "right", "escape"), ids(checkNotNull(BoardEdits.drop(touchpad, Board.ROWS, "escape", "right", true)))[3])
        assertEquals(touchpad, BoardEdits.drop(touchpad, Board.ROWS, "home", "home", after = true))
        // The last one out takes its row with it.
        assertEquals(4, checkNotNull(BoardEdits.drop(touchpad, Board.ROWS, "dictate", "win", after = true)).rows.size)
    }

    @Test
    fun `a button only gets as wide as its row allows`() {
        assertEquals(3, checkNotNull(BoardEdits.change(touchpad, Board.ROWS, "win") { it.copy(width = 3) }).rows[2].buttons.last().width)
        assertNull(BoardEdits.change(touchpad, Board.ROWS, "up") { it.copy(width = 2) })
    }

    @Test
    fun `a side with more than it takes now can still be changed, but not get wider`() {
        val screen = PageKinds.fresh(PageKind.SCREEN).let { it.copy(screen = checkNotNull(it.screen).copy(left = ButtonRow(List(15) { n -> named("x$n") }))) }
        val renamed = checkNotNull(BoardEdits.change(screen, Board.SIDES, "x3") { it.copy(name = "Mine") })
        assertEquals("Mine", BoardEdits.button(renamed, Board.SIDES, "x3")?.name)
        assertNull(BoardEdits.change(screen, Board.SIDES, "x3") { it.copy(width = 2) })
    }

    @Test
    fun `buttons go to the emptier side in full screen, and what leaves the bar waits in its menu`() {
        val screen = PageKinds.fresh(PageKind.SCREEN)
        val added = checkNotNull(BoardEdits.add(screen, Board.SIDES, named("refresh")))
        assertEquals("refresh", ids(added, Board.SIDES)[1].last())
        assertEquals("the bar is its own", ids(screen, Board.BAR), ids(added, Board.BAR))

        val without = BoardEdits.remove(screen, Board.BAR, "undo")
        assertEquals(listOf("undo"), checkNotNull(without.screen).inMenu)
        val back = checkNotNull(BoardEdits.add(without, Board.BAR, named("undo")))
        assertEquals(emptyList<String>(), checkNotNull(back.screen).inMenu)
        // Something of one's own just goes.
        val own = checkNotNull(BoardEdits.add(screen, Board.BAR, named("refresh")))
        assertEquals(screen, BoardEdits.remove(own, Board.BAR, "refresh"))
        // An empty side stays a side.
        val empty = listOf("task_view", "switch_window", "undo", "quality", "monitor").fold(screen) { page, id -> BoardEdits.remove(page, Board.SIDES, id) }
        assertEquals(2, empty.rowsOf(Board.SIDES).size)
    }

    @Test
    fun `the last Left click stays, wherever it is`() {
        val editor = editor()
        fun remove(id: String) = editor.changePage("touchpad") { BoardEdits.remove(it, Board.ROWS, id) }
        assertEquals("a tap still clicks", Changed.Yes, remove("left_click"))
        assertEquals(Changed.Not(Kept.LEFT_CLICK), editor.changePage("touchpad") { it.with(PadGesture.TAP, Act.Named("enter")) })
        assertEquals(1, saves)
        editor.undo()
        assertEquals("with the button there, a tap can do something else", Changed.Yes, editor.changePage("touchpad") { it.with(PadGesture.TAP, Act.Named("enter")) })
        assertEquals(Changed.Not(Kept.LEFT_CLICK), remove("left_click"))
        assertEquals("one that hides with the keyboard doesn't count", Changed.Not(Kept.LEFT_CLICK), editor.changePage("touchpad") { page ->
            BoardEdits.changeRow(page, Board.ROWS, "left_click") { it.copy(withKeyboard = true) }
        })
        assertEquals("a page that scrolls needs none", Changed.Yes, editor.changePage("touchpad") { page ->
            BoardEdits.remove(page.copy(pad = page.pad.copy(moves = Moves.PAGE)), Board.ROWS, "left_click")
        })
        assertEquals(Changed.Not(Kept.LEFT_CLICK), editor.changePage("touchpad") { it.copy(pad = it.pad.copy(moves = Moves.POINTER)) })
    }

    @Test
    fun `one page always shows, and one that opens first does too`() {
        val editor = editor()
        editor.change { it.copy(first = OpensFirst.Page("slides")) }
        assertEquals(OpensFirst.Page("slides"), saved?.first)
        editor.change { PageListEdits.setHidden(it, "slides", hidden = true) }
        assertEquals(OpensFirst.LastUsed, saved?.first)
        for (id in listOf("touchpad", "air_mouse")) assertEquals(Changed.Yes, editor.change { PageListEdits.setHidden(it, id, hidden = true) })
        assertEquals(Changed.Not(Kept.ONE_PAGE), editor.change { PageListEdits.setHidden(it, "screen", hidden = true) })
    }

    @Test
    fun `undo goes back one change at a time, also over putting everything back`() {
        val editor = editor()
        assertFalse(editor.canUndo)
        editor.change { checkNotNull(PageListEdits.add(it, PageKind.VIDEO) { null }).first }
        val video = editor.pages
        assertEquals(Changed.No, editor.change { it })
        editor.putAllBack()
        assertEquals(PageKinds.standard(), editor.pages)
        editor.undo()
        assertEquals(video, editor.pages)
        assertEquals(video, saved)
        editor.undo()
        assertEquals(PageKinds.standard(), saved)
        assertFalse(editor.canUndo)
        repeat(80) { n -> editor.changePage("slides") { it.copy(name = "n$n") } }
        var undone = 0
        while (editor.canUndo) editor.undo().also { undone++ }
        assertEquals(50, undone)
    }

    @Test
    fun `ten pages is the most, and the standard four can't be deleted`() {
        var pages = PageKinds.standard()
        val ids = mutableListOf<String>()
        while (true) {
            val (next, id) = PageListEdits.add(pages, PageKind.EMPTY) { null } ?: break
            pages = next
            ids += id
        }
        assertEquals(10, pages.pages.size)
        assertEquals(6, ids.toSet().size)
        assertEquals(pages, PageListEdits.delete(pages, "screen"))
        assertEquals(9, PageListEdits.delete(pages, ids[2]).pages.size)
        assertEquals("the freed name is used again", ids[2], checkNotNull(PageListEdits.add(PageListEdits.delete(pages, ids[2]), PageKind.TV) { null }).second)
    }

    @Test
    fun `a page put back is as it came, but stays hidden`() {
        val changed = PageKinds.standard().let { all ->
            all.copy(pages = all.pages.map { if (it.id == "slides") it.copy(name = "Talk", hidden = true, rows = it.rows.drop(1)) else it })
        }
        val back = PageListEdits.putBack(changed, "slides") { null }
        assertEquals(PageKinds.fresh(PageKind.SLIDES).copy(hidden = true), back.page("slides"))
        assertTrue(PageKinds.untouched(checkNotNull(back.page("slides"))))
        assertFalse(PageKinds.untouched(checkNotNull(changed.page("slides"))))
    }

    @Test
    fun `gestures go to the other touchpad pages that move the same`() {
        val (two, own) = checkNotNull(PageListEdits.add(PageKinds.standard(), PageKind.EMPTY) { null })
        val (three, tv) = checkNotNull(PageListEdits.add(two, PageKind.TV) { null })
        val changed = three.copy(pages = three.pages.map { if (it.id == own) it.with(PadGesture.UP_3, Act.Named("copy")) else it })
        val copied = PageListEdits.copyGestures(changed, own)
        assertEquals(Act.Named("copy"), copied.page("touchpad")?.does(PadGesture.UP_3))
        assertEquals(changed.page(tv), copied.page(tv))
        assertEquals(changed.page("air_mouse"), copied.page("air_mouse"))
    }

    @Test
    fun `a PC with its own Screen buttons changes only those, and shares the rest`() {
        val own = PageKinds.screen().copy(touchpad = false)
        val editor = editor(PageKinds.standard().copy(screens = mapOf("pc" to own)))
        assertEquals(own, editor.pages.page("screen")?.screen)
        editor.changePage("screen") { BoardEdits.remove(it, Board.BAR, "undo") }
        editor.changePage("screen") { it.copy(name = "Desk") }
        val all = checkNotNull(saved)
        assertEquals("another PC still has the shared ones", PageKinds.screen(), all.on("other").page("screen")?.screen)
        assertEquals("Desk", all.on("other").page("screen")?.name)
        assertEquals(listOf("undo"), all.on("pc").page("screen")?.screen?.inMenu)
        assertEquals(false, all.on("pc").page("screen")?.screen?.touchpad)
    }

    /** Whatever someone does, in whatever order: always a page, a Left click, no more than fits, and it saves. */
    @Test
    fun `nobody can end up without what always stays`() {
        repeat(200) { round ->
            val random = Random(round)
            val editor = editor()
            repeat(120) { oneChange(editor, random) }
            val pages = editor.pages
            assertNull(PageRules.broken(pages.pages))
            assertTrue(pages.pages.size in 4..10)
            assertEquals("round $round", editor.all, PagesJson.read(PagesJson.write(editor.all)))
            for (page in pages.pages) {
                assertTrue(page.rows.size <= RowRoom.ROWS && page.rows.all { it.width in 1..RowRoom.ROW })
                for (board in Board.entries) {
                    val ids = page.rowsOf(board).flatMap { row -> row.buttons.map { it.id } }
                    assertEquals("round $round", ids.size, ids.toSet().size)
                }
            }
            while (editor.canUndo) editor.undo()
            assertNull(PageRules.broken(editor.pages.pages))
        }
    }

    private fun oneChange(editor: PagesEditor, random: Random) {
        val page = editor.pages.pages.random(random)
        val board = if (page.screen != null) listOf(Board.BAR, Board.SIDES).random(random) else Board.ROWS
        val ids = page.rowsOf(board).flatMap { row -> row.buttons.map { it.id } }
        val id = ids.randomOrNull(random) ?: "none"
        when (random.nextInt(14)) {
            0, 1 -> editor.changePage(page.id) { BoardEdits.remove(it, board, id) }
            2, 3 -> editor.changePage(page.id) { BoardEdits.add(it, board, PageButton(it.freshButtonId(), Act.Named(Actions.all.random(random).id), 1 + random.nextInt(3))) ?: it }
            4 -> editor.changePage(page.id) { BoardEdits.step(it, board, id, random.nextBoolean()) ?: it }
            5 -> editor.changePage(page.id) { BoardEdits.drop(it, board, id, ids.randomOrNull(random) ?: id, random.nextBoolean()) ?: it }
            6 -> editor.changePage(page.id) { BoardEdits.change(it, board, id) { b -> b.copy(width = 1 + random.nextInt(3), press = Press.entries.random(random)) } ?: it }
            7 -> editor.changePage(page.id) { it.copy(pad = it.pad.copy(moves = Moves.entries.random(random))) }
            8 -> editor.changePage(page.id) { it.with(PadGesture.entries.random(random), Act.Named(Actions.all.random(random).id)) }
            9 -> editor.change { PageListEdits.setHidden(it, page.id, random.nextBoolean()) }
            10 -> editor.change { PageListEdits.add(it, PageKind.entries.filter { kind -> !kind.standard }.random(random)) { null }?.first ?: it }
            11 -> editor.change { PageListEdits.delete(it, page.id) }
            12 -> editor.change { PageListEdits.move(it, page.id, random.nextBoolean()) }
            13 -> editor.changePage(page.id) { BoardEdits.changeRow(it, board, id) { row -> row.copy(withKeyboard = !row.withKeyboard) } }
        }
    }

    @Test
    fun `saved pages that couldn't have been made here are put right`() {
        val pad = PageKinds.fresh(PageKind.TOUCHPAD)
        val twice = pad.copy(
            hidden = true,
            rows = listOf(ButtonRow(List(9) { named("x$it") }), ButtonRow(listOf(named("x1"), named("wide", width = 9)))),
            pad = PadOptions(speed = 90f),
            gestures = mapOf(PadGesture.TAP to Act.Named("enter")),
        )
        val mended = PageRules.mended(ControlPages(listOf(twice, twice), first = OpensFirst.Page("touchpad")))
        assertNull(PageRules.broken(mended.pages))
        assertEquals(PageKind.entries.filter { it.standard }, mended.pages.map { it.kind })
        val page = checkNotNull(mended.page("touchpad"))
        assertEquals(listOf(6, 3), page.rows.map { it.width })
        assertEquals(2.5f, page.pad.speed)
        assertEquals("a tap clicks again", PadGesture.TAP.standard, page.does(PadGesture.TAP))
        assertEquals(OpensFirst.LastUsed, mended.first)
        assertEquals(ControlPages.MOST, PageRules.mended(ControlPages(List(40) { PageKinds.fresh(PageKind.EMPTY, "own_$it") })).pages.size)
        // Any number of a standard kind, which only a file made by hand has.
        val many = PageRules.mended(ControlPages(List(40) { PageKinds.fresh(PageKind.TOUCHPAD, "own_$it") }))
        assertEquals(ControlPages.MOST, many.pages.size)
        assertTrue(many.pages.map { it.id }.containsAll(PageKinds.standard().pages.map { it.id }))
        val hidden = PageRules.mended(ControlPages(PageKinds.standard().pages.map { it.copy(hidden = true) }))
        assertNotNull(hidden.shown.firstOrNull())
    }
}
