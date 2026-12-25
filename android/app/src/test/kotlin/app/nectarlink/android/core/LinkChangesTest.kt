// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.core.DeviceInfo
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Event
import app.nectarlink.core.Link
import app.nectarlink.core.PairedDevice
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LinkChangesTest {
    private val lan = Link.Online(relayed = false, usb = false, rttMs = 5u)
    private val lanSlower = Link.Online(relayed = false, usb = false, rttMs = 40u)
    private val relay = Link.Online(relayed = true, usb = false, rttMs = 80u)
    private val cable = Link.Online(relayed = false, usb = true, rttMs = 1u)
    private val usbNetwork = Link.Online(relayed = false, usb = false, usbNetwork = true, rttMs = 1u)
    private val bluetooth = Link.Online(relayed = false, usb = false, bluetooth = true, rttMs = 30u)
    private val offline = Link.Offline(lastSeen = 1L)

    @Test
    fun aNewRoundTripTimeOnTheSameSessionIsTheSameConnection() {
        assertTrue(LinkChanges.sameConnection(lan, lanSlower, 7uL, 7uL))
    }

    @Test
    fun aNewSessionOnTheSamePathIsANewConnection() {
        // The PC's app restarted and dialed again: no Offline came between.
        assertFalse(LinkChanges.sameConnection(lan, lanSlower, 7uL, 8uL))
        assertFalse(LinkChanges.sameConnection(lan, lan, 7uL, 8uL))
    }

    @Test
    fun anUnknownSessionSaysNothingEitherWay() {
        assertTrue(LinkChanges.sameConnection(lan, lanSlower, null, 8uL))
        assertTrue(LinkChanges.sameConnection(lan, lanSlower, 7uL, null))
        assertTrue(LinkChanges.sameConnection(lan, lanSlower, null, null))
    }

    @Test
    fun comingUpGoingDownOrMovingIsNeverTheSameConnection() {
        assertFalse(LinkChanges.sameConnection(null, lan, null, 7uL))
        assertFalse(LinkChanges.sameConnection(offline, lan, 7uL, 7uL))
        assertFalse(LinkChanges.sameConnection(lan, offline, 7uL, null))
        assertFalse(LinkChanges.sameConnection(lan, relay, 7uL, 7uL))
        assertFalse(LinkChanges.sameConnection(lan, cable, 7uL, 7uL))
        assertFalse(LinkChanges.sameConnection(lan, usbNetwork, 7uL, 7uL))
        assertFalse(LinkChanges.sameConnection(cable, usbNetwork, 7uL, 7uL))
        assertFalse(LinkChanges.sameConnection(lan, bluetooth, 7uL, 7uL))
        assertFalse(LinkChanges.sameConnection(bluetooth, lan, 7uL, 7uL))
        assertFalse(LinkChanges.sameConnection(offline, offline, null, null))
    }

    private fun pc(link: Link) = PairedDevice(
        id = "pc",
        info = DeviceInfo("Desk", DeviceKind.DESKTOP, "windows", "1", null, null),
        pairedAt = 1,
        link = link,
        canWake = false,
        reconnect = true,
    )

    /** Runs [LinkChanges.catchUp] over what the core says at each look; returns the link shown at the end, and the looks. */
    private fun caughtUp(vararg looks: Link): Pair<Link?, Int> {
        var state = CoreState().withDevices(listOf(pc(offline)))
        var look = 0
        LinkChanges.catchUp(read = { listOf(pc(looks[minOf(look++, looks.lastIndex)])) }) { now ->
            state = now.fold(state) { s, d -> s.reduce(Event.LinkChanged(d.id, d.link)) }
        }
        return state.device("pc")?.link to look
    }

    /** A PC that connects while the app starts was told before the app knew it (#1691). */
    @Test
    fun aPcThatConnectedWhileTheAppReadItsDevicesShowsConnected() {
        // The way it was: nobody hears of it.
        assertNull(CoreState().reduce(Event.LinkChanged("pc", lan)).device("pc"))
        assertEquals(lan to 2, caughtUp(lan))
    }

    @Test
    fun aPcThatLeavesAgainMeanwhileShowsOffline() {
        assertEquals(offline to 3, caughtUp(lan, offline))
        // Only its round-trip time moved: read the same.
        assertEquals(2, caughtUp(lan, lanSlower).second)
        // One that comes and goes at every look doesn't hold the start up.
        assertEquals(5, caughtUp(lan, offline, lan, offline, lan, offline, lan).second)
    }

    @Test
    fun aCoreThatCantBeReadChangesNothing() {
        var shows = 0
        LinkChanges.catchUp(read = { null }) { shows++ }
        assertEquals(0, shows)
    }
}
