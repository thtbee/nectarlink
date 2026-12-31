// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.core.Battery
import app.nectarlink.core.DeviceInfo
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Event
import app.nectarlink.core.Link
import app.nectarlink.core.PairedDevice
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

class PhoneWatchersTest {
    @Test
    fun nothingIsWatchedWithNoPcOnline() {
        assertEquals(
            PhoneWatchers(photos = false, contacts = false, sms = false),
            PhoneWatchers.of(anyOnline = false, photoAccess = true, contactsAccess = true, smsReadable = true),
        )
    }

    @Test
    fun withAPcOnlineEachFollowsItsOwnAccess() {
        assertEquals(
            PhoneWatchers(photos = true, contacts = true, sms = true),
            PhoneWatchers.of(anyOnline = true, photoAccess = true, contactsAccess = true, smsReadable = true),
        )
        assertEquals(
            PhoneWatchers(photos = false, contacts = true, sms = false),
            PhoneWatchers.of(anyOnline = true, photoAccess = false, contactsAccess = true, smsReadable = false),
        )
        assertEquals(
            PhoneWatchers(photos = true, contacts = false, sms = true),
            PhoneWatchers.of(anyOnline = true, photoAccess = true, contactsAccess = false, smsReadable = true),
        )
    }

    private fun pc(id: String, name: String) = PairedDevice(
        id = id,
        info = DeviceInfo(name, DeviceKind.DESKTOP, "windows", "10.0.26200", null, null),
        pairedAt = 10,
        link = Link.Offline(null),
        canWake = false,
        reconnect = true,
    )

    private val paired = CoreState().reduce(Event.DeviceAdded(pc("a", "Desk")))

    @Test
    fun widgetsRedrawForWhatTheyShow() {
        val before = widgetInputs(paired)
        val online = paired.reduce(Event.LinkChanged("a", Link.Online(relayed = false, usb = false, rttMs = 5u)))
        assertNotEquals("a PC coming online", before, widgetInputs(online))
        val charged = paired.reduce(Event.Battery("a", Battery(42u, true, "ac", 28u)))
        assertNotEquals("a PC's battery", before, widgetInputs(charged))
        val renamed = paired.copy(devices = paired.devices.map { it.copy(name = "Study") })
        assertNotEquals("a new name", before, widgetInputs(renamed))
        assertNotEquals("a PC on the phone's own hotspot", before, widgetInputs(paired.copy(onOwnHotspot = true)))
        val unlocks = paired.copy(devices = paired.devices.map { it.copy(unlockEnabled = true) })
        assertNotEquals("an action picked for a widget that works now", before, widgetInputs(unlocks))
    }

    @Test
    fun widgetsDontRedrawForWhatTheyDontShow() {
        val before = widgetInputs(paired)
        val storage = paired.copy(devices = paired.devices.map { it.copy(storageEnabled = true) })
        assertEquals("a setting the widgets don't show", before, widgetInputs(storage))
        val rtt = paired
            .reduce(Event.LinkChanged("a", Link.Online(relayed = false, usb = false, rttMs = 5u)))
        val rttLater = rtt.reduce(Event.LinkChanged("a", Link.Online(relayed = false, usb = false, rttMs = 40u)))
        assertEquals("a new round-trip time on the same link", widgetInputs(rtt), widgetInputs(rttLater))
    }
}
