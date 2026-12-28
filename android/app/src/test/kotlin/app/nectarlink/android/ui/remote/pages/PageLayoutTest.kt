// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Which rows show, and where. */
class PageLayoutTest {
    private val touchpad = PageKinds.fresh(PageKind.TOUCHPAD)
    private val changed = checkNotNull(BoardEdits.add(touchpad, Board.ROWS, PageButton("b1", Act.Named("refresh"))))

    private fun of(page: ControlPage, width: Int, height: Int, keyboard: Boolean = false, padOnly: Boolean = false) =
        PageLayout.of(page, width, height, keyboard, padOnly)

    /** The heights it had before pages: Dictate from 300 dp, the keys from 410. */
    @Test
    fun `the Touchpad as it came hides the same rows for want of room as it always did`() {
        for (height in 0..900) {
            val rows = of(touchpad, 800, height).rows.size
            assertEquals("$height dp", if (height >= 410) 4 else if (height >= 300) 2 else 1, rows)
        }
        assertEquals("typing, all of them", 5, of(touchpad, 360, 200, keyboard = true).rows.size)
        assertEquals(1, of(touchpad, 800, 360, padOnly = true).rows.size)
        assertFalse(of(touchpad, 1280, 700).beside)
    }

    @Test
    fun `Air mouse and Slides as they came show everything everywhere`() {
        for (kind in listOf(PageKind.AIR_MOUSE, PageKind.SLIDES)) {
            val page = PageKinds.fresh(kind)
            for (height in listOf(100, 400, 900)) assertEquals(PageLayout(page.rows), of(page, 1280, height))
        }
    }

    @Test
    fun `no button of a changed page is out of reach`() {
        for (page in listOf(changed) + PageKind.entries.filter { !it.standard }.map { PageKinds.fresh(it, "own_1") }) {
            for (width in listOf(320, 360, 640, 800, 1280)) for (height in 100..900 step 20) {
                val layout = of(page, width, height)
                assertEquals(page.rows.filter { !it.withKeyboard }, layout.rows)
            }
        }
        val small = of(changed, 360, 300)
        assertTrue("there it scrolls", small.scrolls && !small.beside)
        assertEquals("on its side the buttons go beside the pad", true, of(changed, 800, 220).beside)
        assertFalse(of(changed, 360, 600).scrolls)
    }

    @Test
    fun `on a tablet one's own page has its buttons beside the pad, a standard one keeps its shape`() {
        assertTrue(of(PageKinds.fresh(PageKind.VIDEO, "own_1"), 1280, 700).beside)
        assertFalse(of(changed, 1280, 700).beside)
        assertFalse("nothing to be beside", of(PageKinds.fresh(PageKind.GAME, "own_1"), 1280, 700).beside)
    }

    @Test
    fun `a page without a pad shows every row on a phone's side, and scrolls only below a finger's height`() {
        val game = PageKinds.fresh(PageKind.GAME, "own_1")
        assertFalse(of(game, 800, 200).scrolls)
        assertTrue(of(game, 800, 150).scrolls)
    }

    @Test
    fun `rows of keys sit closer together`() {
        val rows = touchpad.rows
        assertEquals(listOf(10, 10, 6, 6), rows.zipWithNext(::gapAfter))
        assertTrue(rows[1].isWide)
        assertFalse(ButtonRow(rows[1].buttons.map { it.copy(name = "Speak") }).isWide)
    }
}
