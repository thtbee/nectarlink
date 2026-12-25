// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.banking

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PauseOutcomeTest {
    private val on = PauseAttempt(wasOn = true, written = true, onAfter = false)
    private val off = PauseAttempt(wasOn = false, written = false, onAfter = false)

    @Test
    fun `everything that was on is off`() {
        val outcome = PauseOutcome.of(listOf("wireless" to on, "usb" to on, "developer" to on, "accessibility" to on))
        assertTrue(outcome.paused)
        assertEquals(listOf("wireless", "usb", "developer", "accessibility"), outcome.turnedOff)
        assertEquals(emptyList<String>(), outcome.stayedOn)
        assertNull(outcome.shortfall)
    }

    @Test
    fun `a refused accessibility write doesn't keep debugging on`() {
        val refused = PauseAttempt(wasOn = true, written = false, onAfter = true)
        val outcome = PauseOutcome.of(listOf("wireless" to on, "usb" to on, "developer" to on, "accessibility" to refused))
        assertTrue(outcome.paused)
        assertEquals(listOf("wireless", "usb", "developer"), outcome.turnedOff)
        assertEquals(listOf("accessibility"), outcome.stayedOn)
        assertEquals(BankingPause.Shortfall.PARTLY, outcome.shortfall)
    }

    @Test
    fun `nothing turned off is not a pause`() {
        val refused = PauseAttempt(wasOn = true, written = false, onAfter = true)
        val outcome = PauseOutcome.of(listOf("wireless" to refused, "usb" to off, "developer" to refused, "accessibility" to off))
        assertFalse(outcome.paused)
        assertEquals(emptyList<String>(), outcome.turnedOff)
        assertEquals(listOf("wireless", "developer"), outcome.stayedOn)
        assertEquals(BankingPause.Shortfall.NOTHING, outcome.shortfall)
    }

    @Test
    fun `mirroring stops whether or not the settings changed`() {
        val refused = PauseAttempt(wasOn = true, written = false, onAfter = true)
        val failed = PauseOutcome.of(listOf("wireless" to refused, "accessibility" to refused))
        val partly = PauseOutcome.of(listOf("wireless" to on, "accessibility" to refused))
        val full = PauseOutcome.of(listOf("wireless" to on, "accessibility" to on))
        for (outcome in listOf(failed, partly, full)) assertTrue(outcome.stopsMirroring)
        // Elevated's helper waits only for a real pause: nothing would start it again otherwise.
        assertFalse(failed.stopsElevated)
        assertTrue(partly.stopsElevated)
        assertTrue(full.stopsElevated)
    }

    @Test
    fun `with everything off already there's nothing to fall short of`() {
        val outcome = PauseOutcome.of(listOf("wireless" to off, "usb" to off, "developer" to off, "accessibility" to off))
        assertTrue(outcome.paused)
        assertEquals(emptyList<String>(), outcome.turnedOff)
        assertNull(outcome.shortfall)
    }

    @Test
    fun `what's read back wins over what the write said`() {
        // Android said yes, but something turned it straight back on (an OEM, say).
        assertFalse(PauseAttempt(wasOn = true, written = true, onAfter = true).offNow)
        // Android said no (or threw), but it's off.
        assertTrue(PauseAttempt(wasOn = true, written = false, onAfter = false).offNow)
        // Unreadable: the write decides.
        assertTrue(PauseAttempt(wasOn = true, written = true, onAfter = null).offNow)
        assertFalse(PauseAttempt(wasOn = true, written = false, onAfter = null).offNow)
    }

    @Test
    fun `a resume keeps what it couldn't turn back on`() {
        val wasOn = mapOf("developer" to true, "usb" to true, "wireless" to false, "accessibility" to true)
        val tried = mutableListOf<String>()
        val notBack = PauseOutcome.notRestored(
            listOf("developer", "usb", "wireless", "accessibility"),
            wasOn = { wasOn.getValue(it) },
            restore = { key -> tried += key; key != "usb" },
        )
        assertEquals(listOf("usb"), notBack)
        // What was off before the pause stays off: never written.
        assertEquals(listOf("developer", "usb", "accessibility"), tried)
    }

    @Test
    fun `a resume that restores everything keeps nothing`() {
        assertEquals(
            emptyList<String>(),
            PauseOutcome.notRestored(listOf("developer", "usb"), wasOn = { true }, restore = { true }),
        )
    }
}
