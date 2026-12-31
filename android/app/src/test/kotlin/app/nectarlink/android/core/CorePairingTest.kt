// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.app.Application
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.PairingFailure
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** [CorePairing] with no node running: answers that reach no core say so, and a stop lets go of discovery. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class CorePairingTest {

    private val host = FakeCoreHost(RuntimeEnvironment.getApplication())
    private val pairing = CorePairing(host, Dispatchers.IO.limitedParallelism(1))

    @Test
    fun aMatchingCodeThatReachesNoCoreFailsInsteadOfWaitingForever() {
        host.updateState { it.copy(pairing = PairingState.Comparing("pc", "1234")) }

        pairing.confirmCode(matches = true)
        host.settle()

        assertEquals(
            PairingState.Failed(PairingFailure.Other("the answer didn't reach the core")),
            host.state.value.pairing,
        )
    }

    @Test
    fun aDeclinedCodeStaysDeclinedWithNoCore() {
        host.updateState { it.copy(pairing = PairingState.Comparing("pc", "1234")) }

        pairing.confirmCode(matches = false)
        host.settle()

        assertEquals(PairingState.Failed(PairingFailure.Declined), host.state.value.pairing)
    }

    @Test
    fun anAnswerWithNoCodeOnScreenChangesNothing() {
        val before = host.state.value
        pairing.confirmCode(matches = true)
        host.settle()
        assertEquals(before, host.state.value)
    }

    @Test
    fun anAskIsTakenUpOrTurnedDownWithoutLosingTheScreen() {
        val ask = PairingAsk("tab", "654321", "Tab", DeviceKind.TABLET)
        host.updateState { it.copy(pairingAsk = ask) }
        pairing.ignoreAsk()
        host.settle()
        assertNull(host.state.value.pairingAsk)
        assertEquals(PairingState.Idle, host.state.value.pairing)

        host.updateState { it.copy(pairingAsk = ask) }
        pairing.compareAsk()
        assertNull(host.state.value.pairingAsk)
        assertEquals(PairingState.Comparing("tab", "654321", "Tab", DeviceKind.TABLET), host.state.value.pairing)
    }

    @Test
    fun aFailedJoinOnlyShowsWhileItStillJoins() {
        val unreachable = PairingFailure.Unreachable
        assertEquals(PairingState.Failed(unreachable), PairingState.Joining.afterFailedJoin(unreachable))
        // The core's event came first and says what it really was.
        val notPairing = PairingState.Failed(PairingFailure.NotPairing)
        assertEquals(notPairing, notPairing.afterFailedJoin(unreachable))
        // Cancelled: nothing failed.
        assertEquals(PairingState.Idle, PairingState.Idle.afterFailedJoin(unreachable))
    }

    @Test
    fun aPairingUnderWayGoesOnWhileTheAppIsLeft() {
        // To look at the Wi-Fi, say, as the screen suggests when joining takes long.
        assertTrue(PairingState.Joining.goesOnOffScreen())
        assertTrue(PairingState.Connecting("pc").goesOnOffScreen())
        assertTrue(PairingState.Comparing("pc", "1234").goesOnOffScreen())
        assertTrue(PairingState.Confirmed("pc", "1234").goesOnOffScreen())
        assertFalse(PairingState.Idle.goesOnOffScreen())
        assertFalse(PairingState.Paired("PC").goesOnOffScreen())
        assertFalse(PairingState.Failed(PairingFailure.Unreachable).goesOnOffScreen())
    }

    @Test
    fun tryingAgainJoinsWithTheSameCodeUntilThePairingIsReset() {
        pairing.joinWithLink("nectarlink://pair")
        assertEquals(1, host.commands)
        pairing.tryAgain()
        assertEquals("joined again, without a new scan", 2, host.commands)
        pairing.resetPairing()
        host.settle()
        pairing.tryAgain()
        host.settle()
        assertEquals("nothing left to try", 2, host.commands)
        assertEquals(PairingState.Idle, host.state.value.pairing)
    }

    /** [FakeCoreHost.starts] counts the times accepting was started or stopped by the screen. */
    @Test
    fun aResetGoesOnAcceptingOnlyWhileTheScreenIsOpen() {
        pairing.resetPairing()
        host.settle()
        assertEquals("no pairing screen, nothing to accept", 0, host.starts)

        pairing.setPairingScreenOpen(true)
        host.settle()
        assertEquals(1, host.starts)
        pairing.resetPairing()
        host.settle()
        assertEquals("accepts again after the reset", 2, host.starts)

        // Left with Back: reset, then closed. The reset starts nothing more.
        pairing.setPairingScreenOpen(false)
        host.settle()
        val closed = host.starts
        pairing.resetPairing()
        host.settle()
        assertEquals(closed, host.starts)
    }

    @Test
    fun theScreensMulticastLockGoesWhenTheRunStops() {
        pairing.setPairingScreenOpen(true)
        host.settle()
        assertTrue(pairing.screenOpen)
        assertTrue(pairing.multicastHeldForTest)

        // stop(): the lock goes; the screen itself may stay open for the next run.
        pairing.releaseMulticast()
        assertFalse(pairing.multicastHeldForTest)
        assertTrue(pairing.screenOpen)
    }

    @Test
    fun pairingStepsWithNoNodeLeaveTheStateAlone() = runBlocking {
        assertNull(pairing.pairingLink())
        pairing.acceptPairing(true)
        pairing.joinWithLink("nectarlink://pair")
        pairing.pairNearby("pc")
        pairing.joinFromOutside("nectarlink://pair")
        host.settle()

        // Core drops a command while no node runs, before it changes anything.
        assertEquals(3, host.commands)
        assertEquals(0, host.stateUpdates)
        assertEquals(emptyList<String>(), host.messages)
    }
}
