// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.core

import app.nectarlink.core.Link
import org.junit.Assert.assertFalse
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
}
