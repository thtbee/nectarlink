// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.bluetooth

import app.nectarlink.android.R
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class BluetoothLinkStatusTest {
    /** Everything in place, a PC offline: the phone waits for it. */
    private val ready = BluetoothLinkFacts(
        enabled = true,
        hasAdapter = true,
        permitted = true,
        adapterOn = true,
        pcPaired = true,
        connectedOverBluetooth = false,
        pcOffline = true,
    )

    private fun status(facts: BluetoothLinkFacts) = BluetoothLinkStatusLogic.status(facts)

    @Test
    fun offWinsOverEverythingElse() {
        assertEquals(BluetoothLinkStatus.OFF, status(ready.copy(enabled = false, hasAdapter = false, permitted = false)))
    }

    @Test
    fun whatsMissingComesInTheOrderItCanBeFixed() {
        assertEquals(BluetoothLinkStatus.NO_BLUETOOTH, status(ready.copy(hasAdapter = false, permitted = false)))
        // Without the permission Android can't say what's paired: ask for that first.
        assertEquals(BluetoothLinkStatus.NEEDS_PERMISSION, status(ready.copy(permitted = false, adapterOn = false, pcPaired = false)))
        assertEquals(BluetoothLinkStatus.BLUETOOTH_OFF, status(ready.copy(adapterOn = false, pcPaired = false)))
        assertEquals(BluetoothLinkStatus.NOT_PAIRED, status(ready.copy(pcPaired = false)))
    }

    @Test
    fun waitingReadyAndConnected() {
        assertEquals(BluetoothLinkStatus.WAITING, status(ready))
        assertEquals(BluetoothLinkStatus.READY, status(ready.copy(pcOffline = false)))
        assertEquals(BluetoothLinkStatus.CONNECTED, status(ready.copy(connectedOverBluetooth = true, pcOffline = false)))
        // A PC on the link is paired, whatever the bonded list said a moment ago.
        assertEquals(BluetoothLinkStatus.CONNECTED, status(ready.copy(connectedOverBluetooth = true, pcPaired = false)))
    }

    @Test
    fun eachMissingThingHasItsButton() {
        assertEquals(BluetoothLinkFix.ALLOW, BluetoothLinkStatusLogic.fix(BluetoothLinkStatus.NEEDS_PERMISSION))
        assertEquals(BluetoothLinkFix.TURN_ON, BluetoothLinkStatusLogic.fix(BluetoothLinkStatus.BLUETOOTH_OFF))
        assertEquals(BluetoothLinkFix.PAIR, BluetoothLinkStatusLogic.fix(BluetoothLinkStatus.NOT_PAIRED))
        for (s in listOf(
            BluetoothLinkStatus.OFF,
            BluetoothLinkStatus.NO_BLUETOOTH,
            BluetoothLinkStatus.READY,
            BluetoothLinkStatus.WAITING,
            BluetoothLinkStatus.CONNECTED,
        )) {
            assertEquals(s.name, BluetoothLinkFix.NONE, BluetoothLinkStatusLogic.fix(s))
        }
        assertEquals(R.string.action_allow, BluetoothLinkStatusLogic.fixLabel(BluetoothLinkFix.ALLOW))
        assertEquals(R.string.bt_link_fix_turn_on, BluetoothLinkStatusLogic.fixLabel(BluetoothLinkFix.TURN_ON))
        assertEquals(R.string.bt_link_fix_pair, BluetoothLinkStatusLogic.fixLabel(BluetoothLinkFix.PAIR))
        assertNull(BluetoothLinkStatusLogic.fixLabel(BluetoothLinkFix.NONE))
    }

    @Test
    fun theLineSaysWhatsHappening() {
        assertNull(BluetoothLinkStatusLogic.text(BluetoothLinkStatus.OFF))
        assertEquals(R.string.bt_link_status_waiting, BluetoothLinkStatusLogic.text(BluetoothLinkStatus.WAITING))
        assertEquals(R.string.bt_link_status_connected, BluetoothLinkStatusLogic.text(BluetoothLinkStatus.CONNECTED))
        assertEquals(R.string.bt_link_status_not_paired, BluetoothLinkStatusLogic.text(BluetoothLinkStatus.NOT_PAIRED))
        BluetoothLinkStatus.entries.filter { it != BluetoothLinkStatus.OFF }.forEach {
            assertTrue(it.name, BluetoothLinkStatusLogic.text(it) != null)
        }
    }

    @Test
    fun onlyWhatNeedsTheUserReadsAsAWarning() {
        assertTrue(BluetoothLinkStatusLogic.needsAction(BluetoothLinkStatus.NEEDS_PERMISSION))
        assertTrue(BluetoothLinkStatusLogic.needsAction(BluetoothLinkStatus.BLUETOOTH_OFF))
        assertTrue(BluetoothLinkStatusLogic.needsAction(BluetoothLinkStatus.NOT_PAIRED))
        assertTrue(BluetoothLinkStatusLogic.needsAction(BluetoothLinkStatus.NO_BLUETOOTH))
        assertFalse(BluetoothLinkStatusLogic.needsAction(BluetoothLinkStatus.WAITING))
        assertFalse(BluetoothLinkStatusLogic.needsAction(BluetoothLinkStatus.READY))
        assertFalse(BluetoothLinkStatusLogic.needsAction(BluetoothLinkStatus.CONNECTED))
    }

    @Test
    fun logWordsAreDistinct() {
        val words = BluetoothLinkStatus.entries.map { it.logWord }
        assertEquals(words.size, words.toSet().size)
    }

    @Test
    fun retriesStartWithinSecondsAndLevelOff() {
        assertEquals(3_000L, BluetoothLinkRetry.waitMs(1))
        assertEquals(5_000L, BluetoothLinkRetry.waitMs(2))
        assertEquals(10_000L, BluetoothLinkRetry.waitMs(3))
        assertEquals(20_000L, BluetoothLinkRetry.waitMs(4))
        assertEquals(30_000L, BluetoothLinkRetry.waitMs(5))
        assertEquals(60_000L, BluetoothLinkRetry.waitMs(6))
        assertEquals(60_000L, BluetoothLinkRetry.waitMs(50))
        // Never shorter than the first wait, even when called before a failure.
        assertEquals(3_000L, BluetoothLinkRetry.waitMs(0))
    }
}
