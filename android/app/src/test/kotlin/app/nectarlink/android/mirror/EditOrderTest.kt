// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class EditOrderTest {
    private val main = ArrayDeque<Runnable>()
    private val done = mutableListOf<String>()
    private val order = EditOrder { step ->
        main.addLast(step)
        true
    }

    private fun EditOrder.queued(what: String) = queue { done += what }
    private fun EditOrder.behind(what: String) = behind { done += what }
    private fun runMain() {
        while (main.isNotEmpty()) main.removeFirst().run()
    }

    @Test
    fun plainInputGoesAtOnceWhenNothingWaits() {
        order.behind("a")
        order.behind("tap")
        assertEquals(listOf("a", "tap"), done)
        assertTrue(main.isEmpty())
    }

    @Test
    fun nothingOvertakesAnEditThatWaits() {
        order.queued("ư")
        order.behind("n")
        order.queued("ợ")
        order.behind("tap")
        assertTrue(done.isEmpty())
        runMain()
        assertEquals(listOf("ư", "n", "ợ", "tap"), done)
        // With all of it done, input goes at once again.
        order.behind("g")
        assertEquals("g", done.last())
    }

    @Test
    fun whatAStepAsksForIsDoneInItsTurn() {
        order.queued("ư")
        // A key that also tells Assist to read the field again, and one that goes to Assist after all.
        order.behind {
            done += "n"
            order.note { done += "forget" }
            order.queue { done += "assist" }
            order.behind { done += "helper" }
        }
        order.queued("ợ")
        runMain()
        assertEquals(listOf("ư", "n", "forget", "assist", "helper", "ợ"), done)
    }

    @Test
    fun aNoteHoldsNothingUp() {
        order.note { done += "forget" }
        order.behind("a")
        assertEquals(listOf("a"), done)
        runMain()
        assertEquals(listOf("a", "forget"), done)
    }

    @Test
    fun aFailedStepDoesntHoldUpTheRest() {
        order.queue { error("the app went away") }
        assertTrue(runCatching { runMain() }.isFailure)
        order.behind("a")
        assertEquals(listOf("a"), done)
    }

    @Test
    fun withoutAMainThreadInputStillGoes() {
        val gone = EditOrder { false }
        assertFalse(gone.queue { done += "edit" })
        gone.behind { done += "a" }
        assertEquals(listOf("a"), done)
    }
}
