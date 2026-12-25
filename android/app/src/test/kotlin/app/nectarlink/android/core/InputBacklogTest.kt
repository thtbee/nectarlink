// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class InputBacklogTest {
    private var now = 10_000L
    private val backlog = InputBacklog(stuckMs = 1_500L, now = { now })

    /** Sends what's queued one at a time, each answered after [answerMs]; how many went out. */
    private fun drain(queued: List<Long>, answerMs: Long): Int {
        var sent = 0
        for (stamp in queued) {
            backlog.sending()
            if (!backlog.isLate(stamp)) {
                sent++
                now += answerMs
            }
            backlog.answered()
        }
        return sent
    }

    @Test
    fun `a delete held while the pc hangs doesn't run when it is back`() {
        backlog.sending()
        val held = List(40) { now += 50; backlog.stamp() }
        now += 1_000
        backlog.answered()
        assertEquals(0, drain(held, answerMs = 5))
        // The next press is a new one.
        now += 1
        assertFalse(backlog.isLate(backlog.stamp()))
    }

    @Test
    fun `a slow link that answers steadily loses nothing`() {
        val queued = List(40) { backlog.stamp() }
        assertEquals(40, drain(queued, answerMs = 300))
    }

    @Test
    fun `a long text answered part by part isn't stuck`() {
        backlog.sending()
        val behind = backlog.stamp()
        repeat(10) {
            now += 400
            backlog.answered()
        }
        assertFalse(backlog.isLate(behind))
    }

    @Test
    fun `a send that got no answer in time makes what waited behind it late`() {
        backlog.sending()
        now += 10
        val behind = backlog.stamp()
        now += 5_000
        backlog.answered()
        assertTrue(backlog.isLate(behind))
    }
}
