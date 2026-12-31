// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.system.ErrnoException
import android.system.Os
import android.system.OsConstants

/** What keeps the network from this app alone, though the phone itself may be on Wi-Fi. */
enum class NetworkBlock {
    /** The app may open no socket at all: GrapheneOS' Network permission is off for it. */
    PERMISSION,

    /**
     * The phone is on Wi-Fi or Ethernet, and Android gives this app no network: most
     * often a VPN that's off while "Block connections without VPN" is on.
     */
    VPN,
    ;

    companion object {
        /**
         * What blocks this app now, or null. For a moment when the app is on screen: in the
         * background, battery savers take its network away for a while too.
         */
        fun now(context: Context): NetworkBlock? = when {
            socketRefused() -> PERMISSION
            noNetworkGiven(context) -> VPN
            else -> null
        }

        /**
         * GrapheneOS says the permission is granted and that there's no network at all
         * (apps from before it would break otherwise), so only opening a socket tells.
         */
        private fun socketRefused(): Boolean = refusedBy {
            Os.close(Os.socket(OsConstants.AF_INET, OsConstants.SOCK_DGRAM, 0))
        }

        /** Whether [open] failed because the app isn't allowed to, not for another reason. */
        internal fun refusedBy(open: () -> Unit): Boolean {
            val failure = runCatching(open).exceptionOrNull() as? ErrnoException ?: return false
            return failure.errno == OsConstants.EPERM || failure.errno == OsConstants.EACCES
        }

        /**
         * `activeNetwork` is null for an app whose network is blocked, while `allNetworks`
         * still lists the Wi-Fi. Android would use that Wi-Fi for the app otherwise.
         */
        @Suppress("DEPRECATION")
        internal fun noNetworkGiven(context: Context): Boolean = runCatching {
            val manager = context.getSystemService(ConnectivityManager::class.java) ?: return false
            manager.activeNetwork == null &&
                manager.allNetworks.any { usable(manager.getNetworkCapabilities(it)) } &&
                // Wi-Fi that connected between the two reads is no block.
                manager.activeNetwork == null
        }.getOrDefault(false)

        /** A Wi-Fi or Ethernet network any app would get: not a VPN, nor the phone's own hotspot. */
        private fun usable(network: NetworkCapabilities?): Boolean = network != null &&
            (network.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
                network.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)) &&
            network.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) &&
            network.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_RESTRICTED) &&
            network.hasCapability(NetworkCapabilities.NET_CAPABILITY_TRUSTED) &&
            network.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
    }
}
