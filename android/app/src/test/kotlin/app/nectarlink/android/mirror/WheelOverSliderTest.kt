// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import java.util.concurrent.CountDownLatch
import java.util.concurrent.atomic.AtomicInteger
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Over a slider the PC's wheel stays a wheel, which doesn't move it. */
class WheelOverSliderTest {
    private var now = 10_000L
    private val looks = AtomicInteger()

    /** A screen with a slider from y 100 to 120. */
    private val wheel = WheelOverSlider(now = { now }, waitMs = 5_000) { _, _, y ->
        looks.incrementAndGet()
        y in 100f..120f
    }

    @Test
    fun `it looks once while the wheel turns in one place`() {
        repeat(5) {
            assertTrue(wheel.at(null, 50f, 110f, density = 2f))
            now += 50
        }
        assertEquals(1, looks.get())
        assertFalse("another place", wheel.at(null, 50f, 130f, density = 2f))
        assertTrue("another display", wheel.at(3, 50f, 110f, density = 2f))
        assertEquals(3, looks.get())
        now += 1_000
        wheel.at(3, 50f, 110f, density = 2f)
        assertEquals("the page may be another by now", 4, looks.get())
    }

    @Test
    fun `an app that doesn't answer gets the wheel, and is asked once`() {
        val answers = CountDownLatch(1)
        val asked = AtomicInteger()
        val slow = WheelOverSlider(now = { now }, waitMs = 10) { _, _, _ ->
            asked.incrementAndGet()
            answers.await()
            false
        }
        assertTrue(slow.at(null, 5f, 5f, density = 1f))
        assertTrue(slow.at(null, 5f, 5f, density = 1f))
        assertTrue("elsewhere too", slow.at(null, 500f, 5f, density = 1f))
        val until = System.nanoTime() + 5_000_000_000
        // The look's thread may start after all three.
        while (asked.get() < 1 && System.nanoTime() < until) Thread.sleep(5)
        assertEquals(1, asked.get())
        answers.countDown()
        while (slow.at(null, 5f, 5f, density = 1f) && System.nanoTime() < until) Thread.sleep(5)
        assertFalse(slow.at(null, 5f, 5f, density = 1f))
    }

    /** A list that scrolls keeps its app busy: the finger mustn't become a wheel in the middle of it. */
    @Test
    fun `while the app is slow, what was found there before counts`() {
        val answers = CountDownLatch(1)
        val asked = AtomicInteger()
        val busy = WheelOverSlider(now = { now }, waitMs = 50) { _, _, _ ->
            if (asked.incrementAndGet() > 1) answers.await()
            false
        }
        val until = System.nanoTime() + 5_000_000_000
        while (busy.at(null, 5f, 5f, density = 1f) && System.nanoTime() < until) Thread.sleep(5)
        repeat(30) {
            now += 100
            assertFalse("notch $it", busy.at(null, 5f, 5f, density = 1f))
        }
        now += 500
        assertFalse("a notch now and then", busy.at(null, 5f, 5f, density = 1f))
        while (asked.get() < 2 && System.nanoTime() < until) Thread.sleep(5)
        assertEquals("still the second look", 2, asked.get())
        answers.countDown()
    }

    @Test
    fun `where nothing can be seen the finger scrolls as before`() {
        val blind = WheelOverSlider(now = { now }, waitMs = 5_000) { _, _, _ -> error("the window is gone") }
        assertFalse(blind.at(null, 5f, 5f, density = 1f))
    }

    private class Node(val under: Boolean = true, val slider: Boolean = false, vararg val children: Node)

    private fun find(root: Node, asked: () -> Unit = {}) = SliderSearch.find(
        listOf(root),
        children = { it.children.size },
        child = { node, i -> asked().let { node.children[i] } },
        contains = { it.under },
        slider = { it.slider },
    )

    @Test
    fun `only a slider under the pointer counts`() {
        val bar = Node(slider = true)
        assertTrue(find(Node(children = arrayOf(Node(), Node(children = arrayOf(bar))))))
        assertFalse(find(Node(children = arrayOf(Node(under = false, slider = true), Node()))))
        assertFalse("not in what lies elsewhere", find(Node(children = arrayOf(Node(under = false, children = arrayOf(bar))))))
    }

    @Test
    fun `a page with thousands of nodes is given up on`() {
        var asked = 0
        assertFalse(find(Node(children = Array(10_000) { Node() })) { asked++ })
        assertTrue("$asked", asked <= SliderSearch.MAX_NODES)
    }
}
