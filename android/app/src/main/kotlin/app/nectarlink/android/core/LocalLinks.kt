// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.core

/**
 * The links a PC could share with the phone right now.
 *
 * @property local Whether there is at least one: Wi-Fi, Ethernet, a USB link,
 *   a VPN, or the phone's own hotspot or tethering.
 * @property mdnsAddresses The IPv4 addresses mDNS should run on, or empty to
 *   leave it on the interface the system picks (see [mdnsAddresses]).
 */
internal data class LocalLinks(
    val local: Boolean,
    val mdnsAddresses: List<String>,
    val wifi: Boolean = false,
) {
    companion object {
        /** Until the first check: as if there were a network, as before it was checked at all. */
        val UNKNOWN = LocalLinks(local = true, mdnsAddresses = emptyList())

        /**
         * Tethering interface names as Android's tethering configuration
         * matches them (USB, Wi-Fi hotspot, Bluetooth, Ethernet), with the
         * names some phone makers use for the hotspot.
         */
        private val TETHER_NAME = Regex(
            "(rndis|usb|ncm|wlan|swlan|softap|ap|ap_br_wlan|ap_br_swlan|wigig|eth|bnep)\\d+|bt-pan",
        )

        /**
         * The addresses of the phone's own hotspot or tethering, sorted.
         *
         * Tethering serves other devices, so Android doesn't list it among
         * the phone's networks: with only mobile data, the phone seems to
         * have no local network even while a laptop sits on its hotspot or
         * USB cable. An interface counts when it is up, isn't one of the
         * phone's networks ([networkInterfaces]), is named like a tethering
         * interface or reported as tethered by the system ([tethered]), and
         * has a private IPv4 address. Wi-Fi Direct groups (`p2p-…`) don't
         * count: they come and go with screen casting and nearby sharing.
         */
        fun tetherAddresses(
            interfaces: List<Interface>,
            networkInterfaces: Set<String>,
            tethered: Set<String> = emptySet(),
        ): List<String> = interfaces
            .asSequence()
            .filter { it.up && !it.loopback && it.name !in networkInterfaces }
            .filter { it.name in tethered || TETHER_NAME.matches(it.name) }
            .flatMap { it.ipv4.asSequence() }
            .filter(::isPrivateIpv4)
            .distinct()
            .sorted()
            .toList()

        /**
         * Where mDNS should run. With no tethering, nothing is named and
         * mDNS stays on the interface the system picks, which is Wi-Fi or
         * Ethernet whenever the phone has one. While tethering, that would be
         * mobile data, so mDNS runs on the tethering links and on the Wi-Fi
         * or Ethernet the phone is on ([lanNetworks], whatever their range:
         * some networks are numbered from public ones), never on mobile data
         * or a VPN.
         */
        fun mdnsAddresses(tether: List<String>, lanNetworks: List<String>): List<String> =
            if (tether.isEmpty()) emptyList() else (tether + lanNetworks).distinct().sorted()

        /**
         * Whether a default-network change should ask the core to re-check paths
         * and redial offline PCs (skipped when [alreadyRechecked] by an mDNS
         * address update, or when neither Wi-Fi nor Away mode is active — mobile
         * data with a VPN app like AdGuard/NextDNS shouldn't wake reconnect loops
         * on every cellular link change).
         */
        fun shouldRecheckNetwork(
            links: LocalLinks,
            awayMode: Boolean,
            alreadyRechecked: Boolean,
        ): Boolean = !alreadyRechecked && (links.wifi || awayMode)

        /**
         * Whether opening/resuming the app should nudge offline auto-reconnecting
         * PCs instead of waiting out their exponential backoff.
         */
        fun shouldNudgeOnResume(
            hasOfflineReconnectingPeer: Boolean,
            hasNetwork: Boolean,
            awayMode: Boolean,
            usbOnly: Boolean,
            dialingPaused: Boolean,
        ): Boolean =
            hasOfflineReconnectingPeer && !usbOnly && !dialingPaused && (hasNetwork || awayMode)

        /** 10/8, 172.16/12 and 192.168/16: what a hotspot or tethering hands out. */
        internal fun isPrivateIpv4(address: String): Boolean {
            val parts = address.split('.')
            if (parts.size != 4) return false
            val octets = parts.map { part -> part.toIntOrNull()?.takeIf { it in 0..255 && part.length <= 3 } ?: return false }
            return when (octets[0]) {
                10 -> true
                172 -> octets[1] in 16..31
                192 -> octets[1] == 168
                else -> false
            }
        }
    }

    /** One of the phone's network interfaces, as [java.net.NetworkInterface] lists it. */
    data class Interface(
        val name: String,
        val up: Boolean,
        val loopback: Boolean,
        val ipv4: List<String>,
    )
}
