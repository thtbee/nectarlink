// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.bluetooth

import app.nectarlink.android.core.Device
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Link
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class BluetoothOnlyTest {
    /** A PC it can be turned on for. */
    private val pc = Device(
        id = "pc", name = "Desk", kind = DeviceKind.DESKTOP, os = "windows", model = null, pairedAt = 1,
        link = Link.Offline(null), bluetoothOnlyPossible = true,
    )

    private fun hold(device: Device, usbOnly: Boolean = false, link: BluetoothLinkStatus = BluetoothLinkStatus.READY) =
        BluetoothOnlyLogic.hold(device, usbOnly, link)

    @Test
    fun nothingHoldsItWhereBothHaveALink() {
        for (link in listOf(BluetoothLinkStatus.READY, BluetoothLinkStatus.WAITING, BluetoothLinkStatus.CONNECTED)) {
            assertEquals(BluetoothOnlyHold.NONE, hold(pc, link = link))
            assertTrue(link.name, BluetoothOnlyLogic.works(link))
        }
    }

    @Test
    fun itSaysWhyItCant() {
        val not = pc.copy(bluetoothOnlyPossible = false)
        assertEquals(BluetoothOnlyHold.MAC, hold(not.copy(os = "macos"), usbOnly = true, link = BluetoothLinkStatus.OFF))
        assertEquals(BluetoothOnlyHold.USB_ONLY, hold(not, usbOnly = true, link = BluetoothLinkStatus.OFF))
        assertEquals(BluetoothOnlyHold.LINK_OFF, hold(not, link = BluetoothLinkStatus.OFF))
        for (link in listOf(
            BluetoothLinkStatus.NO_BLUETOOTH, BluetoothLinkStatus.NEEDS_PERMISSION,
            BluetoothLinkStatus.BLUETOOTH_OFF, BluetoothLinkStatus.NOT_PAIRED,
        )) {
            assertEquals(link.name, BluetoothOnlyHold.LINK, hold(not, link = link))
            assertFalse(link.name, BluetoothOnlyLogic.works(link))
        }
        assertEquals(BluetoothOnlyHold.PC, hold(not))
        assertEquals(BluetoothOnlyHold.ON_THERE, hold(pc.copy(bluetoothOnlyThere = true)))
    }

    /** On, only what the link needs is said: nobody is told to turn on something else first. */
    @Test
    fun onItOnlySaysWhatTheLinkNeeds() {
        val on = pc.copy(bluetoothOnly = true, bluetoothOnlyPossible = false)
        assertEquals(BluetoothOnlyHold.NONE, hold(on, usbOnly = true))
        assertEquals(BluetoothOnlyHold.LINK, hold(on, link = BluetoothLinkStatus.BLUETOOTH_OFF))
    }
}
