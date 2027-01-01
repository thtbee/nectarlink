// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.DialingPause
import app.nectarlink.android.service.ConnectionService.OngoingLook
import app.nectarlink.android.service.ConnectionService.OngoingLook.Line
import app.nectarlink.android.service.ConnectionService.Status
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Link
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

// The ongoing notification changes only when its words or buttons do (#1101):
// each post can bring the status bar down over a full-screen app on some phones.
class OngoingNotificationTest {
    private fun status(
        connected: List<String> = emptyList(),
        paired: Int = 1,
        noNetwork: Boolean = false,
        pause: DialingPause? = null,
        usbOnly: Boolean = false,
    ) = Status(connected, paired, noNetwork, pause, usbOnly)

    @Test
    fun `what it says comes from the connection`() {
        assertEquals(OngoingLook(Line.CONNECTED, pc = "Desk"), OngoingLook.of(status(listOf("Desk"))))
        assertEquals(OngoingLook(Line.CONNECTED_MANY, count = 2), OngoingLook.of(status(listOf("Desk", "Laptop"), paired = 2)))
        assertEquals(OngoingLook(Line.NOT_PAIRED), OngoingLook.of(status(paired = 0)))
        assertEquals(OngoingLook(Line.USB_ONLY), OngoingLook.of(status(usbOnly = true)))
        assertEquals(OngoingLook(Line.NO_NETWORK), OngoingLook.of(status(noNetwork = true)))
        assertEquals(OngoingLook(Line.STOPPED_LOOKING), OngoingLook.of(status(pause = DialingPause.GaveUp)))
        assertEquals(OngoingLook(Line.UNKNOWN_NETWORK), OngoingLook.of(status(pause = DialingPause.UnknownNetwork)))
        assertEquals(OngoingLook(Line.WAITING), OngoingLook.of(status()))
    }

    /** A PC that's only reached over Bluetooth needs no network, so none is missing (#1905). */
    @Test
    fun `without a network it waits for a PC that only uses Bluetooth`() {
        fun pc(id: String, bluetoothOnly: Boolean) = Device(
            id = id, name = id, kind = DeviceKind.DESKTOP, model = null, pairedAt = 1, link = Link.Offline(null), bluetoothOnly = bluetoothOnly,
        )
        val state = CoreState(status = CoreStatus.Ready("id"), hasNetwork = false, dialingPause = DialingPause.GaveUp)
        val only = state.copy(devices = listOf(pc("Desk", true)))
        assertEquals(OngoingLook(Line.WAITING), OngoingLook.of(Status.of(only)))
        val one = state.copy(devices = listOf(pc("Desk", true), pc("Laptop", false)))
        assertEquals(OngoingLook(Line.NO_NETWORK), OngoingLook.of(Status.of(one)))
    }

    /** The first start after an update can take a while; the service has to be running by then. */
    @Test
    fun `while the core starts, a PC may be paired`() {
        val starting = CoreState(status = CoreStatus.Starting)
        assertTrue(StartupReceiver.wantsConnection(starting))
        assertEquals(OngoingLook(Line.WAITING), OngoingLook.of(Status.of(starting)))

        val unpaired = starting.copy(status = CoreStatus.Ready("id"))
        assertFalse(StartupReceiver.wantsConnection(unpaired))
        assertEquals(OngoingLook(Line.NOT_PAIRED), OngoingLook.of(Status.of(unpaired)))
        assertFalse(StartupReceiver.wantsConnection(starting.copy(status = CoreStatus.Failed("no"))))
    }

    @Test
    fun `changes it doesn't show don't post it again`() {
        // Another PC paired while one is connected: the same words.
        assertEquals(OngoingLook.of(status(listOf("Desk"), paired = 1)), OngoingLook.of(status(listOf("Desk"), paired = 2)))
        // A pause while connected doesn't show.
        assertEquals(OngoingLook.of(status(listOf("Desk"))), OngoingLook.of(status(listOf("Desk"), pause = DialingPause.GaveUp)))
        // Two PCs, whichever two: "Connected to 2 PCs".
        assertEquals(
            OngoingLook.of(status(listOf("Desk", "Laptop"), paired = 3)),
            OngoingLook.of(status(listOf("Desk", "Tower"), paired = 3)),
        )
        // Different words do.
        assertNotEquals(OngoingLook.of(status(listOf("Desk"))), OngoingLook.of(status(listOf("Laptop"))))
        assertNotEquals(OngoingLook.of(status(listOf("Desk"))), OngoingLook.of(status()))
    }

    @Test
    fun `a PC that drops waits a moment before it shows as gone`() {
        val connected = OngoingLook.of(status(listOf("Desk")))
        val waiting = OngoingLook.of(status())
        assertTrue(OngoingLook.waitsBeforeShowing(connected, waiting))
        assertTrue(OngoingLook.waitsBeforeShowing(connected, OngoingLook.of(status(noNetwork = true))))
        assertTrue(ConnectionService.DROP_GRACE_MS in 3_000L..15_000L)
    }

    @Test
    fun `anything else shows at once`() {
        val connected = OngoingLook.of(status(listOf("Desk")))
        val waiting = OngoingLook.of(status())
        // Connecting, and one PC to another.
        assertFalse(OngoingLook.waitsBeforeShowing(waiting, connected))
        assertFalse(OngoingLook.waitsBeforeShowing(connected, OngoingLook.of(status(listOf("Desk", "Laptop"), paired = 2))))
        // Waiting to stopped looking.
        assertFalse(OngoingLook.waitsBeforeShowing(waiting, OngoingLook.of(status(pause = DialingPause.GaveUp))))
        // Unpaired: nothing to come back.
        assertFalse(OngoingLook.waitsBeforeShowing(connected, OngoingLook.of(status(paired = 0))))
        // Nothing shown yet.
        assertFalse(OngoingLook.waitsBeforeShowing(null, waiting))
    }
}
