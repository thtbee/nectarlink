// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import app.nectarlink.android.elevated.WirelessDebuggingGuard.Change
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class WirelessDebuggingGuardTest {
    private class MemoryStore : WirelessDebuggingGuard.Store {
        override var approved: List<String> = emptyList()
        override var declined: Map<String, Long> = emptyMap()
    }

    private var clock = 1_000_000L
    private val store = MemoryStore()
    private val guard = WirelessDebuggingGuard(store) { clock }

    private fun mayTurnOn(network: String?, developerOptions: Boolean = true) =
        guard.mayTurnOn(turnsOn = true, canWrite = true, developerOptions = developerOptions, network = network)

    @Test
    fun onlyNetworksWhereItWorkedOnceAnyHas() {
        guard.worked(HOME)
        assertTrue(mayTurnOn(HOME))
        assertFalse("never on a network Android hasn't allowed (#922)", mayTurnOn(PARENTS))
        assertFalse("not on a network it can't tell apart", mayTurnOn(null))
    }

    @Test
    fun beforeItWorkedAnywhereAnyNetworkMayBeTriedOnce() {
        assertTrue("phones set up before this keep turning it on", mayTurnOn(HOME))
    }

    @Test
    fun neverWithoutTheSwitchThePermissionOrDeveloperOptions() {
        guard.worked(HOME)
        assertFalse(guard.mayTurnOn(turnsOn = false, canWrite = true, developerOptions = true, network = HOME))
        assertFalse(guard.mayTurnOn(turnsOn = true, canWrite = false, developerOptions = true, network = HOME))
        assertFalse(mayTurnOn(HOME, developerOptions = false))
    }

    @Test
    fun itsOwnWriteIsNotTheUserTurningItOn() {
        guard.seen(false)
        guard.wroteOn()
        clock += 1_500
        assertEquals("would reset the backoff and loop (#922)", Change.None, guard.onChanged(on = true, quiet = false))
        guard.onChanged(on = false, quiet = false)
        clock += WirelessDebuggingGuard.OWN_WRITE_MS
        assertEquals(Change.TurnedOn, guard.onChanged(on = true, quiet = false))
    }

    @Test
    fun cancelOnTheAndroidPromptIsANoForThatNetwork() {
        // The reporter's loop: nothing learned yet, on a network Android hasn't allowed.
        guard.seen(false)
        assertTrue(mayTurnOn(PARENTS))
        guard.wroteOn()
        assertEquals(Change.None, guard.onChanged(on = true, quiet = false))
        clock += 4_000
        assertEquals(Change.MaybeDeclined, guard.onChanged(on = false, quiet = false))
        clock += 3_000
        assertTrue(guard.confirmDecline(PARENTS, PARENTS, stillOff = true, wasRunning = false, developerOptions = true))
        clock += 10 * 60_000L
        assertFalse("no prompt again on that network", mayTurnOn(PARENTS))
        assertTrue("another network still may be tried", mayTurnOn(HOME))
        clock += WirelessDebuggingGuard.DECLINE_MS
        assertTrue("a no doesn't last forever", mayTurnOn(PARENTS))
    }

    @Test
    fun turnedOffByHandBeforeTheHelperStartedIsANo() {
        guard.worked(HOME)
        guard.seen(true)
        assertEquals(Change.MaybeDeclined, guard.onChanged(on = false, quiet = false))
        assertTrue(guard.confirmDecline(HOME, HOME, stillOff = true, wasRunning = false, developerOptions = true))
        assertFalse(mayTurnOn(HOME))
    }

    @Test
    fun leavingOrChangingTheWifiIsNotANo() {
        guard.seen(true)
        guard.onChanged(on = false, quiet = false)
        assertFalse(guard.confirmDecline(HOME, null, stillOff = true, wasRunning = false, developerOptions = true))
        assertFalse(guard.confirmDecline(HOME, PARENTS, stillOff = true, wasRunning = false, developerOptions = true))
        assertFalse(guard.confirmDecline(null, null, stillOff = true, wasRunning = false, developerOptions = true))
        assertFalse("back on: nothing to decline", guard.confirmDecline(HOME, HOME, stillOff = false, wasRunning = false, developerOptions = true))
        assertTrue(store.declined.isEmpty())
    }

    @Test
    fun whileTheHelperRanOnlyAClearNoCounts() {
        guard.worked(HOME)
        // Roaming to another access point turns it off too; long after Elevated's write that's no answer.
        guard.wroteOn()
        clock += WirelessDebuggingGuard.DECLINE_WINDOW_MS
        assertFalse(guard.confirmDecline(HOME, HOME, stillOff = true, wasRunning = true, developerOptions = true))
        assertTrue(mayTurnOn(HOME))
        // Developer options turned off.
        assertTrue(guard.confirmDecline(HOME, HOME, stillOff = true, wasRunning = true, developerOptions = false))
        assertFalse(mayTurnOn(HOME))
    }

    @Test
    fun switchedOffAgainRightAfterElevatedTurnedItBackOnIsANo() {
        guard.worked(HOME)
        guard.wroteOn()
        clock += 30_000
        assertTrue(guard.confirmDecline(HOME, HOME, stillOff = true, wasRunning = true, developerOptions = true))
        assertFalse(mayTurnOn(HOME))
    }

    @Test
    fun heldOrPausedChangesMeanNothing() {
        guard.seen(true)
        assertEquals(Change.None, guard.onChanged(on = false, quiet = true))
        assertEquals(Change.None, guard.onChanged(on = true, quiet = true))
        assertEquals("no change, no event", Change.None, guard.onChanged(on = true, quiet = false))
    }

    @Test
    fun theUserTurningItOnOrTryAgainLiftsTheNo() {
        guard.worked(HOME)
        guard.seen(true)
        guard.onChanged(on = false, quiet = false)
        guard.confirmDecline(HOME, HOME, stillOff = true, wasRunning = false, developerOptions = true)
        assertFalse(mayTurnOn(HOME))
        guard.turnedOnBySomeoneElse(HOME)
        assertTrue(mayTurnOn(HOME))

        assertFalse(mayTurnOn(PARENTS))
        guard.userAsked(PARENTS)
        assertTrue("Try again may turn it on once where it never worked", mayTurnOn(PARENTS))
        guard.wroteOn()
        guard.onChanged(on = true, quiet = false)
        guard.onChanged(on = false, quiet = false)
        assertTrue(guard.confirmDecline(PARENTS, PARENTS, stillOff = true, wasRunning = false, developerOptions = true))
        assertFalse("a second Cancel ends it", mayTurnOn(PARENTS))
    }

    @Test
    fun workingSomewhereApprovesItAndKeepsTheNewest() {
        guard.userAsked(PARENTS)
        guard.worked(PARENTS)
        assertEquals(listOf(PARENTS), store.approved)
        repeat(WirelessDebuggingGuard.MAX_APPROVED) { guard.worked("net$it") }
        assertEquals(WirelessDebuggingGuard.MAX_APPROVED, store.approved.size)
        assertFalse("the oldest goes", PARENTS in store.approved)
        guard.worked("net0")
        assertEquals("net0", store.approved.last())
        assertEquals(WirelessDebuggingGuard.MAX_APPROVED, store.approved.size)
    }

    @Test
    fun declinesSurviveTheTripThroughPreferences() {
        val declined = mapOf(HOME to 5L, PARENTS to 1_700_000_000_000L)
        assertEquals(declined, WirelessDebuggingGuard.decodeDeclined(WirelessDebuggingGuard.encodeDeclined(declined)))
        assertEquals(emptyMap<String, Long>(), WirelessDebuggingGuard.decodeDeclined(null))
        assertEquals(mapOf(HOME to 5L), WirelessDebuggingGuard.decodeDeclined("$HOME=5,broken,=7,x=y"))
    }

    private companion object {
        const val HOME = "a1b2c3d4e5f60718"
        const val PARENTS = "0f1e2d3c4b5a6978"
    }
}
