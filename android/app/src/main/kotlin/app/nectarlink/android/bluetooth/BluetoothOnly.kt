// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.bluetooth

import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.Device

/**
 * What keeps a PC from being reached over nothing but Bluetooth (#1905), or from being
 * connected that way, in the order its row says it.
 */
enum class BluetoothOnlyHold {
    NONE,

    /** A Mac has no such link. */
    MAC,

    /** "USB only" is on for the whole phone. */
    USB_ONLY,

    /** The phone's Bluetooth link is off. */
    LINK_OFF,

    /** The link is on and something is missing for it ([BluetoothLinkStatusLogic.text]). */
    LINK,

    /** It's on for this phone on the PC, though not here: the two haven't met over Bluetooth since. */
    ON_THERE,

    /** The PC keeps no Bluetooth link up, or its NectarLink is older. */
    PC,
}

object BluetoothOnlyLogic {
    fun hold(device: Device, usbOnly: Boolean, link: BluetoothLinkStatus): BluetoothOnlyHold = when {
        // On, it can always be turned off: only what the link itself needs is said.
        device.bluetoothOnly -> if (BluetoothLinkStatusLogic.needsAction(link)) BluetoothOnlyHold.LINK else BluetoothOnlyHold.NONE
        device.os == "macos" -> BluetoothOnlyHold.MAC
        usbOnly -> BluetoothOnlyHold.USB_ONLY
        link == BluetoothLinkStatus.OFF -> BluetoothOnlyHold.LINK_OFF
        BluetoothLinkStatusLogic.needsAction(link) -> BluetoothOnlyHold.LINK
        device.bluetoothOnlyThere -> BluetoothOnlyHold.ON_THERE
        !device.bluetoothOnlyPossible -> BluetoothOnlyHold.PC
        else -> BluetoothOnlyHold.NONE
    }

    /** Whether the link works, so the core can offer it to PCs: it only waits for one, or has one. */
    fun works(link: BluetoothLinkStatus): Boolean = when (link) {
        BluetoothLinkStatus.READY, BluetoothLinkStatus.WAITING, BluetoothLinkStatus.CONNECTED -> true
        else -> false
    }
}

/** The PCs that are only reached over Bluetooth, which "USB only" and a link that's off would cut off. */
internal val CoreState.onlyOverBluetooth: List<Device> get() = devices.filter { it.bluetoothOnly }

/** Whether a network can bring any of the paired devices: not when each is only reached over Bluetooth. */
internal val CoreState.networkHelps: Boolean get() = devices.isEmpty() || devices.any { !it.bluetoothOnly }
