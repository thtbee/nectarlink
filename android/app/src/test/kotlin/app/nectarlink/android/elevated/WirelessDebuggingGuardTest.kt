// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import app.nectarlink.android.elevated.WirelessDebuggingGuard.Change
import app.nectarlink.android.elevated.WirelessDebuggingGuard.WifiId
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WirelessDebuggingGuardTest {
    private class MemoryStore : WirelessDebuggingGuard.Store {
        override var approved: List<String> = emptyList()
        override var declined: Map<String, Long> = emptyMap()
    }

    private var clock = 1_000_000L
    private val store = MemoryStore()
    private var guard = WirelessDebuggingGuard(store) { clock }

    /** The app restarted: what's kept is only what the store holds. */
    private fun restart() {
        guard = WirelessDebuggingGuard(store) { clock }
    }

    private fun mayTurnOn(network: WifiId?, developerOptions: Boolean = true) =
        guard.mayTurnOn(turnsOn = true, canWrite = true, developerOptions = developerOptions, network = network)

    /** Elevated turns it on, Android shows its prompt and the user taps Cancel. */
    private fun cancelled(network: WifiId) {
        guard.wroteOn(network)
        assertEquals(Change.None, guard.onChanged(on = true, quiet = false))
        clock += 4_000
        assertEquals(Change.MaybeDeclined, guard.onChanged(on = false, quiet = false))
        clock += 3_000
        assertTrue(guard.confirmDecline(network, network, stillOff = true, wasRunning = false, developerOptions = true))
    }

    @Test
    fun onlyNetworksWhereItWorkedOnceAnyHas() {
        guard.worked(HOME)
        assertTrue(mayTurnOn(HOME))
        assertFalse("never on a network Android hasn't allowed (#922)", mayTurnOn(PARENTS))
        assertFalse("not on a network it can't tell apart", mayTurnOn(null))
        restart()
        assertFalse("a fingerprint that never worked stays out after a restart", mayTurnOn(PARENTS))
    }

    @Test
    fun beforeItWorkedAnywhereAnyNetworkMayBeTried() {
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
        guard.wroteOn(HOME)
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
        cancelled(PARENTS)
        clock += 10 * 60_000L
        assertFalse("no prompt again on that network", mayTurnOn(PARENTS))
        guard.networkChanged()
        assertFalse("not after joining it again either", mayTurnOn(PARENTS))
        assertTrue("another network still may be tried", mayTurnOn(HOME))
    }

    /**
     * Elevated writes 1, Android (or the user) sets 0 again before the
     * observer runs, and both callbacks read 0: the Cancel still counts.
     */
    @Test
    fun aCancelBeforeTheObserverSawItOnStillCounts() {
        guard.seen(false)
        guard.wroteOn(PARENTS)
        clock += 2_000
        assertEquals(Change.MaybeDeclined, guard.onChanged(on = false, quiet = false))
        assertEquals("once is enough", Change.None, guard.onChanged(on = false, quiet = false))
        clock += 3_000
        assertTrue(guard.confirmDecline(PARENTS, PARENTS, stillOff = true, wasRunning = false, developerOptions = true))
        assertFalse(mayTurnOn(PARENTS))
    }

    /**
     * A retry can run between Cancel and [WirelessDebuggingGuard.confirmDecline]
     * a few seconds later. Even where Elevated may otherwise turn it on (it
     * worked here, Try again, an approved access point), it doesn't then:
     * that would bring the prompt back and hide the Cancel.
     */
    @Test
    fun noWriteWhileACancelIsBeingDecided() {
        for (bypass in listOf("worked", "try again", "access point")) {
            val network = if (bypass == "access point") HOME_AP1 else HOME
            restart()
            store.approved = emptyList()
            store.declined = emptyMap()
            when (bypass) {
                "worked" -> guard.worked(HOME)
                "try again" -> guard.userAsked(HOME)
                else -> {
                    guard.worked(HOME_AP1)
                    restart()
                }
            }
            guard.seen(false)
            assertTrue(bypass, mayTurnOn(network))
            guard.wroteOn(network)
            assertEquals(Change.None, guard.onChanged(on = true, quiet = false))
            clock += 1_000
            assertEquals(bypass, Change.MaybeDeclined, guard.onChanged(on = false, quiet = false))
            clock += 2_000
            assertFalse("$bypass: a retry 2 s after Cancel doesn't write", mayTurnOn(network))
            clock += 1_000
            assertTrue(guard.confirmDecline(network, network, stillOff = true, wasRunning = false, developerOptions = true))
            assertFalse("$bypass: and the Cancel counts", mayTurnOn(network))
        }
    }

    @Test
    fun whenTheOffWasntANoRetriesGoOn() {
        guard.worked(HOME)
        guard.seen(true)
        assertEquals(Change.MaybeDeclined, guard.onChanged(on = false, quiet = false))
        assertFalse(mayTurnOn(HOME))
        // The Wi-Fi changed meanwhile: not a no, and Elevated may turn it on again.
        assertFalse(guard.confirmDecline(HOME, PARENTS, stillOff = true, wasRunning = true, developerOptions = true))
        assertTrue(mayTurnOn(HOME))
        // Were the check never to run, the hold ends by itself.
        guard.onChanged(on = true, quiet = false)
        guard.onChanged(on = false, quiet = false)
        assertFalse(mayTurnOn(HOME))
        clock += WirelessDebuggingGuard.AWAIT_MS
        assertTrue(mayTurnOn(HOME))
    }

    @Test
    fun aSettledOffWithoutAWriteOrAnOnIsNothing() {
        guard.seen(false)
        assertEquals(Change.None, guard.onChanged(on = false, quiet = false))
        guard.wroteOn(HOME)
        assertEquals(Change.None, guard.onChanged(on = false, quiet = true))
        assertEquals("a quiet change ends the pending write", Change.None, guard.onChanged(on = false, quiet = false))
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
        assertFalse(guard.confirmDecline(HOME_AP1, HOME_AP2, stillOff = true, wasRunning = false, developerOptions = true))
        assertFalse("back on: nothing to decline", guard.confirmDecline(HOME, HOME, stillOff = false, wasRunning = false, developerOptions = true))
        assertTrue(mayTurnOn(HOME))
        assertTrue(store.declined.isEmpty())
    }

    @Test
    fun whileTheHelperRanOnlyAClearNoCounts() {
        guard.worked(HOME)
        // Roaming to another access point turns it off too; long after Elevated's write that's no answer.
        guard.wroteOn(HOME)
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
        guard.wroteOn(HOME)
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
        assertTrue("Try again may turn it on where it never worked", mayTurnOn(PARENTS))
        cancelled(PARENTS)
        assertFalse("a second Cancel ends it", mayTurnOn(PARENTS))
    }

    // ---- Networks told apart only by their fingerprint (no location access) ----

    /**
     * Two homes can share a fingerprint. Where it worked, a matching one
     * gets one try per join, not a standing yes.
     */
    @Test
    fun aMatchingFingerprintGetsOneTryEachTimeThePhoneJoins() {
        guard.worked(HOME)
        restart()
        assertTrue(mayTurnOn(HOME))
        guard.wroteOn(HOME)
        assertFalse("no second try on the same join", mayTurnOn(HOME))
        guard.networkChanged()
        assertTrue(mayTurnOn(HOME))
        guard.wroteOn(HOME)
        guard.worked(HOME)
        assertTrue("worked here this time: a yes until the app restarts", mayTurnOn(HOME))
    }

    @Test
    fun aNoOnAFingerprintIsntKeptPastARestart() {
        guard.worked(HOME)
        cancelled(HOME)
        assertFalse(mayTurnOn(HOME))
        assertTrue("a fingerprint's no isn't stored", store.declined.isEmpty())
        restart()
        assertTrue("another home with this fingerprint isn't refused for good", mayTurnOn(HOME))
    }

    // ---- Networks told apart by their access point ----

    @Test
    fun anAccessPointsYesAndNoAreKept() {
        guard.worked(HOME_AP1)
        assertEquals(listOf(HOME.fingerprint, HOME_AP1.accessPoint), store.approved)
        restart()
        guard.wroteOn(HOME_AP1)
        assertTrue("its access point is a standing yes", mayTurnOn(HOME_AP1))

        // The same fingerprint behind another access point: one try per join, and its no is kept.
        assertFalse("tried on this join already", mayTurnOn(HOME_AP2))
        guard.networkChanged()
        assertTrue(mayTurnOn(HOME_AP2))
        cancelled(HOME_AP2)
        assertTrue("the no is that access point's, not the fingerprint's", mayTurnOn(HOME_AP1))
        restart()
        assertFalse("the no on that access point outlives the app", mayTurnOn(HOME_AP2))
        assertTrue("and doesn't touch the one that works", mayTurnOn(HOME_AP1))
        clock += WirelessDebuggingGuard.DECLINE_MS
        guard.networkChanged()
        assertTrue("a no doesn't last forever", mayTurnOn(HOME_AP2))
    }

    @Test
    fun workingSomewhereApprovesItAndKeepsTheNewest() {
        guard.userAsked(PARENTS)
        guard.worked(PARENTS)
        assertEquals(listOf(PARENTS.fingerprint), store.approved)
        repeat(WirelessDebuggingGuard.MAX_APPROVED) { guard.worked(WifiId("net$it")) }
        assertEquals(WirelessDebuggingGuard.MAX_APPROVED, store.approved.size)
        assertFalse("the oldest goes", PARENTS.fingerprint in store.approved)
        guard.worked(WifiId("net0"))
        assertEquals("net0", store.approved.last())
        assertEquals(WirelessDebuggingGuard.MAX_APPROVED, store.approved.size)
    }

    @Test
    fun anAccessPointIdHidesTheBssidAndIgnoresHiddenOnes() {
        val id = WirelessDebuggingGuard.accessPoint("AA:BB:CC:DD:EE:01")
        assertEquals(id, WirelessDebuggingGuard.accessPoint("aa:bb:cc:dd:ee:01"))
        assertTrue(id!!.startsWith(WirelessDebuggingGuard.ACCESS_POINT))
        assertFalse(id.contains("aa:bb"))
        assertNotEquals(id, WirelessDebuggingGuard.accessPoint("aa:bb:cc:dd:ee:02"))
        assertNull("Android's stand-in without location access", WirelessDebuggingGuard.accessPoint("02:00:00:00:00:00"))
        assertNull(WirelessDebuggingGuard.accessPoint(null))
        assertNull(WirelessDebuggingGuard.accessPoint("<unknown ssid>"))
    }

    @Test
    fun declinesSurviveTheTripThroughPreferences() {
        val declined = mapOf("ap:0011223344556677" to 5L, "ap:8899aabbccddeeff" to 1_700_000_000_000L)
        assertEquals(declined, WirelessDebuggingGuard.decodeDeclined(WirelessDebuggingGuard.encodeDeclined(declined)))
        assertEquals(emptyMap<String, Long>(), WirelessDebuggingGuard.decodeDeclined(null))
        assertEquals(
            "a fingerprint's no, or a broken entry, isn't read back",
            mapOf("ap:0011223344556677" to 5L),
            WirelessDebuggingGuard.decodeDeclined("ap:0011223344556677=5,a1b2c3d4e5f60718=9,broken,=7,x=y"),
        )
    }

    private companion object {
        val HOME = WifiId("a1b2c3d4e5f60718")
        val PARENTS = WifiId("0f1e2d3c4b5a6978")
        val HOME_AP1 = WifiId(HOME.fingerprint, WirelessDebuggingGuard.accessPoint("aa:bb:cc:dd:ee:01"))
        val HOME_AP2 = WifiId(HOME.fingerprint, WirelessDebuggingGuard.accessPoint("aa:bb:cc:dd:ee:02"))
    }
}
