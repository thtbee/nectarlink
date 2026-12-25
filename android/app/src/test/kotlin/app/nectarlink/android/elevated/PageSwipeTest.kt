// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class PageSwipeTest {
    private class Screen(val width: Float, val height: Float, val density: Float)

    /** A phone, one with fewer pixels, the first turned, and a tablet both ways. */
    private val screens = listOf(
        Screen(1080f, 2400f, 2.8f),
        Screen(720f, 1600f, 2f),
        Screen(2400f, 1080f, 2.8f),
        Screen(1600f, 2560f, 2f),
        Screen(2560f, 1600f, 2f),
    )

    private fun Screen.page(y: Float, down: Boolean, x: Float = 0.5f): PageSwipe =
        checkNotNull(PageSwipe.of(x * width, y * height, width, height, density, down))

    private fun everyPage(check: (screen: Screen, page: PageSwipe, down: Boolean) -> Unit) {
        for (screen in screens) for (y in 0..10) for (down in listOf(true, false)) check(screen, screen.page(y / 10f, down), down)
    }

    @Test
    fun aPageGoesTheRightWayAndStaysClearOfTheBars() = everyPage { screen, page, down ->
        assertEquals(down, page.toY < page.fromY)
        assertTrue(page.fromY / screen.height in 0.19f..0.81f)
        assertTrue(page.toY / screen.height in 0.07f..0.93f)
        // Not a press held long enough for a menu.
        assertTrue("${page.durationMs}", page.durationMs in 100f..350f)
    }

    /** Pages turn from 400 dp a second; Android measures the speed over the last tenth of a second. */
    @Test
    fun theFingerLiftsFastEnoughToTurnAPage() = everyPage { screen, page, _ ->
        val end = page.durationMs
        val moved = Math.abs(page.yAt(end) - page.yAt(end - 100))
        assertTrue("$moved", moved / screen.density / 0.1f >= 590f)
        assertEquals(page.toY, page.yAt(end), 0.5f)
        assertEquals(page.fromY, page.yAt(0f), 0.5f)
    }

    @Test
    fun theFingerNeverTurnsBack() = everyPage { _, page, down ->
        val way = (0..400).map { page.yAt(it.toFloat()) }
        assertTrue(way.zipWithNext().all { (a, b) -> if (down) b <= a + 0.01f else b >= a - 0.01f })
    }

    @Test
    fun aListMovesAboutAPageWithItsGlide() = everyPage { screen, page, _ ->
        val glide = PageSwipe.glide(page.endSpeed * 1000 / screen.density) * screen.density
        assertEquals(0.75f, (Math.abs(page.toY - page.fromY) + glide) / screen.height, 0.02f)
    }

    @Test
    fun itStartsAtThePointerWhereTheresRoom() {
        val phone = screens[0]
        assertEquals(0.6f * phone.height, phone.page(0.6f, down = true).fromY, 0.5f)
        assertEquals(0.4f * phone.height, phone.page(0.4f, down = false).fromY, 0.5f)
        assertEquals(0.3f * phone.width, phone.page(0.5f, down = true, x = 0.3f).x, 0.5f)
        // Off the sides, where Android takes a swipe as Back.
        assertEquals(0.1f * phone.width, phone.page(0.5f, down = true, x = 0f).x, 0.5f)
        assertEquals(0.9f * phone.width, phone.page(0.5f, down = true, x = 1f).x, 0.5f)
    }

    @Test
    fun oneFingerGoesDownMovesAndLifts() {
        val page = screens[0].page(0.7f, down = true)
        var clock = 1_000L
        val steps = mutableListOf<Pair<Char, Float>>()
        page.play(now = { clock }, sleep = { clock += it }) { action, _, y -> steps += action to y }
        assertEquals(MultiTouch.DOWN to page.fromY, steps.first())
        assertEquals(MultiTouch.UP to page.toY, steps.last())
        val moves = steps.drop(1).dropLast(1)
        assertTrue(moves.size > 20 && moves.all { it.first == MultiTouch.MOVE })
        assertTrue(clock - 1_000 - page.durationMs in 0f..8f)
    }

    /** A phone that's busy as it ends: the finger's last way is a move, not just where it lifts. */
    @Test
    fun aLateEndStillMovesThere() {
        val page = screens[0].page(0.7f, down = true)
        var clock = 0L
        val steps = mutableListOf<Pair<Char, Float>>()
        page.play(now = { clock }, sleep = { clock += if (clock > 200) 300 else it }) { action, _, y -> steps += action to y }
        assertEquals(listOf(MultiTouch.MOVE to page.toY, MultiTouch.UP to page.toY), steps.takeLast(2))
    }

    /** Cut short, it leaves no finger down, and the next one starts afresh (#1633). */
    @Test
    fun theFingerLiftsWhateverHappens() {
        val page = screens[0].page(0.5f, down = false)
        val touch = MultiTouch()
        var clock = 0L
        var steps = 0
        fun play(failAt: Int) = page.play(now = { clock }, sleep = { clock += it }) { action, x, y ->
            touch.handle(-1, MultiTouch.Line(0, action, x, y), clock)
            check(++steps != failAt)
        }
        assertThrows(IllegalStateException::class.java) { play(failAt = 5) }
        assertTrue("a finger stayed down", touch.liftAll(null).isEmpty())
        play(failAt = -1)
        assertTrue(touch.liftAll(null).isEmpty())
    }

    @Test
    fun theHelperReadsWhatTheAppWrites() {
        val line = PageSwipe.line(540f, 1200f, 1080f, 2400f, 2.8f, down = false)
        assertEquals("PG 540.0 1200.0 1080.0 2400.0 2.8 -1", line)
        val read = checkNotNull(PageSwipe.parse(line.removePrefix("PG ")))
        val page = screens[0].page(0.5f, down = false)
        assertEquals(listOf(page.x, page.fromY, page.toY, page.endSpeed), listOf(read.x, read.fromY, read.toY, read.endSpeed))
        for (bad in listOf("", "1 2 3 4 5", "1 2 3 4 5 0", "1 2 3 4 5 x", "1 2 0 4 5 1", "1 2 3 -4 5 1", "NaN 2 3 4 5 1", "1 2 3 4 5 1 6")) {
            assertNull(bad, PageSwipe.parse(bad))
        }
    }
}
