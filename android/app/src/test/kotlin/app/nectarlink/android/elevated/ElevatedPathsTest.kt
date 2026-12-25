// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import app.nectarlink.android.core.Device
import app.nectarlink.android.elevated.ElevatedPaths.Path
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Link
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ElevatedPathsTest {
    private fun order(
        root: Boolean = false,
        shizuku: Boolean = false,
        paired: Boolean = false,
        usbCable: Boolean = false,
        usbGrace: Boolean = false,
    ) = ElevatedPaths.order(root, shizuku, paired, usbCable, usbGrace)

    @Test
    fun aCableToAPcComesBeforeWirelessDebugging() {
        // #1272: plugged in and paired for Wireless debugging, the PC is asked first.
        assertEquals(listOf(Path.Usb, Path.WirelessDebugging), order(paired = true, usbCable = true))
    }

    @Test
    fun withoutACableWirelessDebuggingComesFirstAndThePcIsStillAsked() {
        assertEquals(listOf(Path.WirelessDebugging, Path.Usb), order(paired = true))
        assertEquals(listOf(Path.Usb), order())
    }

    @Test
    fun rootAndShizukuStayFirst() {
        assertEquals(
            listOf(Path.Root, Path.Shizuku, Path.Usb, Path.WirelessDebugging),
            order(root = true, shizuku = true, paired = true, usbCable = true),
        )
    }

    @Test
    fun rightAfterAUsbHelperEndedOnlyThePcIsAsked() {
        assertEquals(listOf(Path.Usb), order(paired = true, usbCable = true, usbGrace = true))
        // The cable came out: Wireless debugging again.
        assertEquals(listOf(Path.WirelessDebugging, Path.Usb), order(paired = true, usbGrace = true))
    }

    @Test
    fun theUsbGraceLastsAWhile() {
        assertFalse(ElevatedPaths.inUsbGrace(endedAt = null, now = 5_000L))
        assertTrue(ElevatedPaths.inUsbGrace(endedAt = 1_000L, now = 1_000L))
        assertTrue(ElevatedPaths.inUsbGrace(endedAt = 1_000L, now = 1_000L + ElevatedPaths.USB_GRACE_MS - 1))
        assertFalse(ElevatedPaths.inUsbGrace(endedAt = 1_000L, now = 1_000L + ElevatedPaths.USB_GRACE_MS))
        // A clock that went back (it never should) doesn't hold it back forever.
        assertFalse(ElevatedPaths.inUsbGrace(endedAt = 10_000L, now = 1_000L))
    }

    @Test
    fun aNetworkChangeLeavesARunningHelperAlone() {
        // #1272: Wi-Fi coming on while the helper runs over USB.
        assertFalse(ElevatedPaths.startsOnNetworkChange(running = true, held = false, holdingOff = false))
        assertFalse(ElevatedPaths.startsOnNetworkChange(running = false, held = true, holdingOff = false))
        assertFalse(ElevatedPaths.startsOnNetworkChange(running = false, held = false, holdingOff = true))
        assertTrue(ElevatedPaths.startsOnNetworkChange(running = false, held = false, holdingOff = false))
    }
}

class HelperRestartsTest {
    private val delays = longArrayOf(2_000L, 5_000L, 10_000L, 20_000L)
    private val steady = 30_000L

    @Test
    fun failedTriesWaitLongerEachTime() {
        val restarts = HelperRestarts(delays, steady)
        assertEquals(listOf(2_000L, 5_000L, 10_000L, 20_000L, 20_000L), List(5) { restarts.nextWait() })
        restarts.retriesDone()
        assertEquals(2_000L, restarts.nextWait())
    }

    @Test
    fun aHelperThatKeepsEndingRightAfterItStartsIsStartedLessAndLessOften() {
        // #1272: each start counted as working, so this went on every two seconds.
        val restarts = HelperRestarts(delays, steady)
        var now = 0L
        val waits = List(4) {
            restarts.up(now)
            restarts.retriesDone()
            now += 3_000L
            restarts.down(now)
            restarts.nextWait().also { now += it }
        }
        assertEquals(listOf(5_000L, 10_000L, 20_000L, 20_000L), waits)
    }

    @Test
    fun aHelperThatRanSteadilyStartsOverQuickly() {
        val restarts = HelperRestarts(delays, steady)
        restarts.up(0L)
        restarts.down(1_000L)
        restarts.up(10_000L)
        restarts.down(10_000L + steady)
        assertEquals(2_000L, restarts.nextWait())
        assertFalse(restarts.holdsOff(10_000L + steady))
    }

    @Test
    fun anEndIsCountedOnce() {
        // The shell and the socket of one helper both say it ended.
        val restarts = HelperRestarts(delays, steady)
        restarts.up(0L)
        restarts.down(1_000L)
        restarts.down(1_100L)
        assertEquals(5_000L, restarts.nextWait())
    }

    @Test
    fun aStopOnPurposeIsntAnEarlyEnd() {
        val restarts = HelperRestarts(delays, steady)
        restarts.up(0L)
        restarts.stopped()
        restarts.down(1_000L)
        assertEquals(2_000L, restarts.nextWait())
        assertFalse(restarts.holdsOff(1_000L))
    }

    @Test
    fun startsNobodyAskedForWaitOutAHelperThatEndedEarly() {
        val restarts = HelperRestarts(delays, steady)
        assertFalse(restarts.holdsOff(0L))
        restarts.up(0L)
        restarts.down(1_000L)
        assertEquals(5_000L, restarts.holdOffLeft(1_000L))
        assertEquals(1_000L, restarts.holdOffLeft(5_000L))
        assertFalse(restarts.holdsOff(6_000L))
        // A helper running again holds nothing off.
        restarts.up(2_000L)
        assertFalse(restarts.holdsOff(2_500L))
    }

    @Test
    fun aNetworkChangeDoesntUndoTheWaitForAHelperThatKeepsEnding() {
        val restarts = HelperRestarts(delays, steady)
        restarts.up(0L)
        restarts.down(1_000L)
        restarts.nextWait()
        restarts.networkChanged()
        assertTrue(restarts.holdsOff(2_000L))
        assertEquals(5_000L, restarts.nextWait())
    }

    @Test
    fun resetStartsEverythingOver() {
        val restarts = HelperRestarts(delays, steady)
        restarts.up(0L)
        restarts.down(1_000L)
        restarts.nextWait()
        restarts.reset()
        assertFalse(restarts.holdsOff(1_500L))
        assertEquals(2_000L, restarts.nextWait())
    }

    private fun device(id: String, kind: DeviceKind, link: Link) = Device(id = id, name = id, kind = kind, model = null, pairedAt = 0, link = link)

    @Test
    fun onlyConnectedPcsThatOfferItAreAskedTheCablesFirst() {
        val wifi = Link.Online(relayed = false, rttMs = 5u)
        val devices = listOf(
            device("phone", DeviceKind.PHONE, Link.Online(relayed = false, usb = true, rttMs = 5u)),
            device("wifi", DeviceKind.LAPTOP, wifi),
            device("old", DeviceKind.DESKTOP, wifi),
            device("away", DeviceKind.DESKTOP, Link.Offline(null)),
            device("cable", DeviceKind.DESKTOP, Link.Online(relayed = false, usb = true, rttMs = 5u)),
        )
        assertEquals(listOf("cable", "wifi"), ElevatedPaths.usbStarters(devices) { it.id != "old" }.map { it.id })
    }
}
