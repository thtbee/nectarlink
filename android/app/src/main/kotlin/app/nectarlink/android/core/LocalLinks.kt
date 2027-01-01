// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.core.Link

/**
 * The links a PC could share with the phone right now.
 *
 * @property local Whether there is at least one: Wi-Fi, Ethernet, a USB link,
 *   a VPN, or the phone's own hotspot or tethering.
 * @property mdnsAddresses The IPv4 addresses mDNS should run on, or empty to
 *   leave it on the interface the system picks (see [mdnsAddresses]).
 * @property onOwnHotspot Whether the phone serves a hotspot or tethering and
 *   hasn't joined Wi-Fi, Ethernet or a USB link itself, so a PC it reaches
 *   directly is on that hotspot (#1351). A VPN doesn't change that: DNS
 *   filters run as one on mobile data.
 * @property hotspotAddresses The phone's own addresses on the hotspot and
 *   tethering links it serves, empty without one.
 */
internal data class LocalLinks(
    val local: Boolean,
    val mdnsAddresses: List<String>,
    val wifi: Boolean = false,
    val onOwnHotspot: Boolean = false,
    val hotspotAddresses: List<String> = emptyList(),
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
         * Tethering serves other devices rather than giving the phone upstream
         * connectivity: on older Android it isn't listed among the phone's
         * networks at all, and on Android 15+ it is marked
         * `NET_CAPABILITY_LOCAL_NETWORK` and excluded from [networkInterfaces]
         * by [classify]. An interface counts when it is up, isn't one of the
         * phone's upstream networks ([networkInterfaces]), is named like a
         * tethering interface or reported as tethered by the system
         * ([tethered]), and has a private IPv4 address. Wi-Fi Direct groups
         * (`p2p-…`) don't count: they come and go with screen casting and
         * nearby sharing.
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
         * Combines the system's networks ([networks]) with raw interfaces
         * ([interfaces]) and tethered interface names ([tethered]).
         *
         * From Android 15 (API 35), Android exposes the phone's own hotspot
         * and tethering links in `ConnectivityManager.allNetworks` with
         * `NET_CAPABILITY_LOCAL_NETWORK` ([SystemNetwork.localOnly]). Those
         * are downstream links hosted by the phone rather than upstream
         * networks it joined: skipping them here keeps them out of
         * `networkInterfaces` so [tetherAddresses] still finds the hotspot or
         * tethering interface and binds mDNS there instead of mobile data,
         * while Wi-Fi Direct (`p2p-…`) and Thread stay excluded and the
         * phone's own hotspot doesn't look like joined Wi-Fi.
         */
        fun classify(
            networks: List<SystemNetwork>,
            interfaces: List<Interface>,
            tethered: Set<String> = emptySet(),
        ): LocalLinks {
            val networkInterfaces = mutableSetOf<String>()
            val lanAddresses = mutableListOf<String>()
            var local = false
            var lan = false
            var wifi = false
            for (network in networks) {
                if (network.localOnly) continue
                network.iface?.let(networkInterfaces::add)
                if (network.wifi) wifi = true
                if (network.local) local = true
                if (network.lan) {
                    lan = true
                    lanAddresses.addAll(network.ipv4)
                }
            }
            val tether = tetherAddresses(interfaces, networkInterfaces, tethered)
            return LocalLinks(
                local = local || tether.isNotEmpty(),
                mdnsAddresses = mdnsAddresses(tether, lanAddresses),
                wifi = wifi,
                onOwnHotspot = tether.isNotEmpty() && !lan,
                hotspotAddresses = tether,
            )
        }

        /**
         * Whether [link] runs over the phone's own hotspot or tethering: a
         * direct link (not a relay, the cable or Bluetooth) while the phone
         * serves one and is on no other network ([LocalLinks.onOwnHotspot]).
         * The phone isn't on Wi-Fi then, but the PC is on its hotspot (#1351).
         */
        fun overOwnHotspot(link: Link, onOwnHotspot: Boolean): Boolean =
            onOwnHotspot && link is Link.Online &&
                !link.relayed && !link.usb && !link.usbNetwork && !link.bluetooth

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

    /**
     * One entry from [android.net.ConnectivityManager.getAllNetworks], reduced
     * to what [classify] needs.
     *
     * @property localOnly True when the system marks this network with
     *   `NET_CAPABILITY_LOCAL_NETWORK` (Android 15+): a downstream network the
     *   phone itself hosts (Wi-Fi hotspot, tethering, Wi-Fi Direct group, or
     *   Thread) rather than an upstream network it joined.
     */
    data class SystemNetwork(
        val iface: String?,
        val localOnly: Boolean = false,
        val wifi: Boolean = false,
        val local: Boolean = false,
        val lan: Boolean = false,
        val ipv4: List<String> = emptyList(),
    )
}
