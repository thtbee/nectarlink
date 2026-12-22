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

    private fun CoreState.cards() = homeDeviceCards(devices).map { it.id }

    private fun CoreState.link(id: String, link: Link) = reduce(Event.LinkChanged(id, link))

    @Test
    fun withNothingConnectedPcsComeFirstInPairingOrder() {
        assertEquals(listOf("pc1", "pc2", "phone1", "tablet"), start.cards())
    }

    @Test
    fun connectingInAnyOrderLeavesTheCardsWhereTheyAre() {
        val inPairingOrder = listOf("pc1", "pc2", "phone1", "tablet")
        var state = start.link("pc2", lan)
        assertEquals(inPairingOrder, state.cards())
        state = state.link("tablet", lan).link("pc1", lan)
        assertEquals(inPairingOrder, state.cards())
        assertEquals(inPairingOrder, state.link("pc1", Link.Offline(1L)).cards())
        assertEquals(inPairingOrder, state.withDevicesOffline().cards())
        assertEquals(listOf("pc2", "phone1", "tablet"), state.reduce(Event.DeviceRemoved("pc1")).cards())
    }

    @Test
    fun theSameDeviceShowsAtEveryStartWhicheverConnectsFirst() {
        for (first in listOf("pc1", "pc2")) {
            val cards = homeDeviceCards(start.link(first, lan).devices)
            assertEquals("pc1", resolveHomeDevice(cards, null)?.id)
            assertEquals("pc2", resolveHomeDevice(cards, "pc2")?.id)
        }
    }

    @Test
    fun savedHomeDeviceSelectionSurvivesEmptyStartupAndReordering() {
        val cards = homeDeviceCards(start.link("pc1", lan).devices)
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
