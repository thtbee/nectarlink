// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class HoldQueueTest {
    private val queue = HoldQueue()

    @Test
    fun repeatsDontPileUpWhileOneWaits() {
        val first = queue.add("pc", listOf("w"), emptyList())!!
        repeat(20) { assertNull(queue.add("pc", listOf("w"), emptyList())) }
        queue.sending(first)
        val again = queue.add("pc", listOf("w"), emptyList())
        assertNotNull("the PC lets go without it", again)
        assertFalse(again!!.changed)
    }

    @Test
    fun aQuickPressAndReleaseBothGo() {
        val all = listOf(listOf("w"), emptyList(), listOf("w"), emptyList())
        val queued = all.mapNotNull { queue.add("pc", it, emptyList()) }
        assertEquals(all, queued.map { it.keys })
        assertTrue(queued.all { it.changed })
        assertTrue(queued.last().isEmpty)
    }

    @Test
    fun anEarlierOnesTurnDoesntFreeTheLastPlace() {
        val press = queue.add("pc", listOf("w"), emptyList())!!
        queue.add("pc", emptyList(), emptyList())
        queue.sending(press)
        assertNull(queue.add("pc", emptyList(), emptyList()))
    }

    @Test
    fun anotherPcAndTheButtonsCount() {
        queue.add("pc", listOf("w"), emptyList())
        assertNotNull(queue.add("other", listOf("w"), emptyList()))
        val dragging = queue.add("other", listOf("w"), listOf("left"))
        assertNotNull(dragging)
        assertFalse(dragging!!.isEmpty)
    }

    @Test
    fun whatWasSaidStaysAsItWas() {
        val down = mutableListOf("w")
        val hold = queue.add("pc", down, emptyList())!!
        down.clear()
        assertEquals(listOf("w"), hold.keys)
    }
}
