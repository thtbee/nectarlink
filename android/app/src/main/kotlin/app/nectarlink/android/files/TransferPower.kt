// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import app.nectarlink.android.service.NetworkAwake
import app.nectarlink.core.Link
import app.nectarlink.core.Transfer
import app.nectarlink.core.TransferStatus

/**
 * Keeps the phone's Wi-Fi out of power save while files move to or from a
 * PC, or a LocalSend device ([NetworkAwake]): each running transfer holds,
 * renewed by its progress, and lets go when it's done, paused, waiting or
 * stopped. One that stops moving without saying so lets go after [IDLE_MS].
 * Only transfers over Wi-Fi hold; one over a USB cable, Bluetooth or mobile
 * data doesn't.
 */
internal object TransferPower {
    private const val KEY = "transfer:"

    /** How long a running transfer holds without any progress. */
    private const val IDLE_MS = 10 * 60 * 1000L

    /** [transfer] changed; [link] is how its device is connected (null for a LocalSend device). */
    fun update(context: Context, transfer: Transfer, link: Link?) {
        val key = KEY + transfer.id
        if (transfer.status !is TransferStatus.Running) {
            NetworkAwake.release(context, key)
            return
        }
        // Whether it's over Wi-Fi is worked out once, when it starts holding.
        if (!NetworkAwake.renew(context, key, IDLE_MS) && overWifi(link) { activeIsWifi(context) }) {
            NetworkAwake.hold(context, key, IDLE_MS)
        }
    }

    /** The core stopped: none of its transfers runs any more. */
    fun releaseAll(context: Context) {
        NetworkAwake.releaseAll(context) { it.startsWith(KEY) }
    }

    /**
     * Whether a transfer with a device connected by [link] goes over the
     * phone's Wi-Fi: a direct LAN connection, and LocalSend (LAN only), do;
     * a cable or Bluetooth doesn't; a relay does when Wi-Fi is the phone's
     * network ([activeIsWifi], asked only then).
     */
    internal fun overWifi(link: Link?, activeIsWifi: () -> Boolean): Boolean = when (link) {
        null -> true
        is Link.Online -> when {
            link.usb || link.usbNetwork || link.bluetooth -> false
            link.relayed -> activeIsWifi()
            else -> true
        }
        else -> activeIsWifi()
    }

    private fun activeIsWifi(context: Context): Boolean = runCatching {
        val manager = context.getSystemService(ConnectivityManager::class.java) ?: return false
        manager.getNetworkCapabilities(manager.activeNetwork)?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true
    }.getOrDefault(false)
}
