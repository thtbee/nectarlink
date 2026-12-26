// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import app.nectarlink.core.Link
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class TransferPowerTest {
    private val wifi = { true }
    private val mobile = { false }
    private val unasked = { throw AssertionError("the phone's network isn't needed here") }

    private fun online(relayed: Boolean = false, usb: Boolean = false, bluetooth: Boolean = false, usbNetwork: Boolean = false) =
        Link.Online(relayed = relayed, usb = usb, bluetooth = bluetooth, usbNetwork = usbNetwork, rttMs = 5u)

    @Test
    fun `a direct lan connection is over wi-fi`() {
        assertTrue(TransferPower.overWifi(online(), unasked))
    }

    @Test
    fun `a localsend device is on the lan`() {
        assertTrue(TransferPower.overWifi(null, unasked))
    }

    @Test
    fun `a cable or bluetooth isn't wi-fi`() {
        assertFalse(TransferPower.overWifi(online(usb = true), unasked))
        assertFalse(TransferPower.overWifi(online(usbNetwork = true), unasked))
        assertFalse(TransferPower.overWifi(online(bluetooth = true), unasked))
    }

    @Test
    fun `a relay is over wi-fi only when the phone is on wi-fi`() {
        assertTrue(TransferPower.overWifi(online(relayed = true), wifi))
        assertFalse(TransferPower.overWifi(online(relayed = true), mobile))
    }

    @Test
    fun `a device not online goes by the phone's network`() {
        assertTrue(TransferPower.overWifi(Link.Connecting, wifi))
        assertFalse(TransferPower.overWifi(Link.Offline(null), mobile))
    }
}
