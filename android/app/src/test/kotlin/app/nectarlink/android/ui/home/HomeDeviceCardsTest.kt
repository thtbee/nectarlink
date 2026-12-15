// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import app.nectarlink.android.core.CoreState
import app.nectarlink.core.DeviceInfo
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Event
import app.nectarlink.core.Link
import app.nectarlink.core.PairedDevice
import org.junit.Assert.assertEquals
import org.junit.Test

class HomeDeviceCardsTest {
    private fun paired(id: String, kind: DeviceKind, pairedAt: Long, online: Boolean = false) = PairedDevice(
        id = id,
        info = DeviceInfo(id, kind, if (kind == DeviceKind.DESKTOP) "windows" else "android", "1", null, null),
        pairedAt = pairedAt,
        link = if (online) lan else Link.Offline(null),
        canWake = false,
        reconnect = true,
    )

    private val lan = Link.Online(relayed = false, usb = false, rttMs = 5u)

    /** Two PCs and two phones, none connected, paired in this order. */
    private val start = listOf(
        paired("phone1", DeviceKind.PHONE, 10),
        paired("pc1", DeviceKind.DESKTOP, 20),
        paired("tablet", DeviceKind.TABLET, 30),
        paired("pc2", DeviceKind.DESKTOP, 40),
    ).fold(CoreState()) { state, device -> state.reduce(Event.DeviceAdded(device)) }

    private fun CoreState.cards() = homeDeviceCards(devices, connectedOrder).map { it.id }

    private fun CoreState.link(id: String, link: Link) = reduce(Event.LinkChanged(id, link))

    @Test
    fun withNothingConnectedPcsComeFirstInPairingOrder() {
        assertEquals(listOf("pc1", "pc2", "phone1", "tablet"), start.cards())
    }

    @Test
    fun connectedDevicesComeFirstTheOneConnectedLongestFirst() {
        var state = start.link("tablet", lan)
        assertEquals(listOf("tablet", "pc1", "pc2", "phone1"), state.cards())
        state = state.link("pc2", lan)
        assertEquals(listOf("tablet", "pc2", "pc1", "phone1"), state.cards())
        state = state.link("phone1", lan)
        assertEquals(listOf("tablet", "pc2", "phone1", "pc1"), state.cards())

        // A new round-trip time changes nothing; going offline puts it back in its place.
        state = state.link("tablet", Link.Online(relayed = false, usb = false, rttMs = 40u))
        assertEquals(listOf("tablet", "pc2", "phone1", "pc1"), state.cards())
        state = state.link("tablet", Link.Offline(1L))
        assertEquals(listOf("pc2", "phone1", "pc1", "tablet"), state.cards())

        // Back again, it's the one connected most recently.
        state = state.link("tablet", lan)
        assertEquals(listOf("pc2", "phone1", "tablet", "pc1"), state.cards())
        // Moving to another path isn't connecting again.
        state = state.link("pc2", Link.Online(relayed = true, usb = false, rttMs = 90u))
        assertEquals(listOf("pc2", "phone1", "tablet", "pc1"), state.cards())
    }

    @Test
    fun unpairedAndOfflineDevicesLeaveTheConnectedOrder() {
        var state = start.link("pc1", lan).link("phone1", lan)
        assertEquals(listOf("pc1", "phone1"), state.connectedOrder)
        state = state.reduce(Event.DeviceRemoved("pc1"))
        assertEquals(listOf("phone1"), state.connectedOrder)
        assertEquals(listOf("phone1", "pc2", "tablet"), state.cards())
        state = state.withDevicesOffline()
        assertEquals(emptyList<String>(), state.connectedOrder)
        assertEquals(listOf("pc2", "phone1", "tablet"), state.cards())
    }

    @Test
    fun aReadBackListKeepsWhoConnectedFirst() {
        val state = start.link("pc2", lan).link("tablet", lan)
        // The core's list read again: pc1 came online meanwhile, pc2 still is.
        val reloaded = state.withDevices(
            listOf(
                paired("phone1", DeviceKind.PHONE, 10),
                paired("pc1", DeviceKind.DESKTOP, 20, online = true),
                paired("tablet", DeviceKind.TABLET, 30, online = true),
                paired("pc2", DeviceKind.DESKTOP, 40, online = true),
            ),
        )
        assertEquals(listOf("pc2", "tablet", "pc1"), reloaded.connectedOrder)
        assertEquals(listOf("pc2", "tablet", "pc1", "phone1"), reloaded.cards())
    }

    @Test
    fun aConnectedDeviceTheOrderDoesntKnowYetComesAfterTheKnownOnes() {
        val state = start.link("tablet", lan)
        val devices = state.devices.map { if (it.id == "pc2") it.copy(link = lan) else it }
        assertEquals(listOf("tablet", "pc2", "pc1", "phone1"), homeDeviceCards(devices, state.connectedOrder).map { it.id })
    }

    @Test
    fun savedHomeDeviceSelectionSurvivesEmptyStartupAndReordering() {
        val cards = homeDeviceCards(start.link("pc1", lan).devices, listOf("pc1"))
        // Before devices load, the saved choice is not overwritten.
        assertEquals("pc2", reconcileSelectedHomeDeviceId("pc2", emptyList()))
        assertEquals(null, resolveHomeDevice(emptyList(), "pc2"))

        // Once devices load, the saved choice wins even when another device is first.
        assertEquals("pc2", resolveHomeDevice(cards, "pc2")?.id)
        assertEquals("pc2", reconcileSelectedHomeDeviceId("pc2", cards))

        // Without a saved choice, Home shows the first card and does not overwrite preferences.
        assertEquals("pc1", resolveHomeDevice(cards, null)?.id)
        assertEquals(null, reconcileSelectedHomeDeviceId(null, cards))

        // Only when the device list is loaded and the saved ID is truly gone does it fall back.
        val withoutPc2 = cards.filterNot { it.id == "pc2" }
        assertEquals("pc1", resolveHomeDevice(withoutPc2, "pc2")?.id)
        assertEquals("pc1", reconcileSelectedHomeDeviceId("pc2", withoutPc2))
    }
}
