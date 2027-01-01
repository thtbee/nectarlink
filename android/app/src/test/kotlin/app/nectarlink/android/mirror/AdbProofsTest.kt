// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import app.nectarlink.android.mirror.AdbProofs.Companion.HOLDS_MS
import app.nectarlink.android.mirror.AdbProofs.Companion.RENEW_MS
import app.nectarlink.android.mirror.AdbProofs.Companion.RETRY_BLOCKED_MS
import app.nectarlink.android.mirror.AdbProofs.Companion.RETRY_MS
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** How long a PC's USB debugging access counts once shown, and when it's asked for again. */
class AdbProofsTest {
    private var now = 1_000_000L
    private val proofs = AdbProofs { now }

    private fun ask(pc: String, proved: Boolean, takesMs: Long = 0L) {
        val ticket = checkNotNull(proofs.ask(pc, blocked = false))
        now += takesMs
        proofs.answered(pc, ticket, proved)
    }

    @Test
    fun nothingCountsUntilThatPcShowedIt() {
        assertFalse(proofs.holds("a"))
        ask("a", proved = true)
        assertTrue(proofs.holds("a"))
        assertFalse("another PC's proof isn't this one's", proofs.holds("b"))
        ask("b", proved = false)
        assertFalse(proofs.holds("b"))
    }

    @Test
    fun aProofRunsOutCountedFromTheQuestion() {
        ask("a", proved = true, takesMs = 5_000L)
        now += HOLDS_MS - 5_001L
        assertTrue(proofs.holds("a"))
        now += 1L
        assertFalse(proofs.holds("a"))
    }

    @Test
    fun aFreshProofIsLeftAloneAndRenewedBeforeItRunsOut() {
        ask("a", proved = true)
        assertNull(proofs.ask("a", blocked = false))
        now += RENEW_MS
        val ticket = proofs.ask("a", blocked = false)
        assertNotNull(ticket)
        assertTrue("it counts while it's renewed", proofs.holds("a"))
        // Taken away on the phone meanwhile: the PC can't show it any more.
        proofs.answered("a", ticket!!, proved = false)
        assertFalse(proofs.holds("a"))
    }

    @Test
    fun aPcIsAskedOnceAtATimeAndNotAgainRightAfterANo() {
        val ticket = proofs.ask("a", blocked = false)!!
        now += 700L
        assertEquals(700L, proofs.askingFor("a"))
        assertNull(proofs.ask("a", blocked = true))
        proofs.answered("a", ticket, proved = false)
        assertNull(proofs.askingFor("a"))
        assertNull(proofs.ask("a", blocked = true))
        now += RETRY_BLOCKED_MS
        assertNull("only what's in its way asks this soon", proofs.ask("a", blocked = false))
        proofs.answered("a", proofs.ask("a", blocked = true)!!, proved = false)
        now += RETRY_MS
        assertNotNull(proofs.ask("a", blocked = false))
    }

    @Test
    fun theCableOutOrDebuggingOffEndsEveryProofAtOnce() {
        ask("a", proved = true)
        ask("b", proved = false)
        val late = proofs.ask("c", blocked = false)!!
        proofs.changed()
        assertFalse(proofs.holds("a"))
        // An answer to a question from before it says nothing about now.
        assertFalse(proofs.answered("c", late, proved = true))
        assertFalse(proofs.holds("c"))
        for (pc in listOf("a", "b", "c")) {
            val again = proofs.ask(pc, blocked = false)
            assertNotNull("$pc is asked again at once", again)
            assertTrue("and that answer counts", proofs.answered(pc, again!!, proved = true))
            assertTrue(proofs.holds(pc))
        }
    }
}
