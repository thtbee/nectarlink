// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.core.Link
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LocalLinksTest {
    private fun nic(name: String, vararg ipv4: String, up: Boolean = true, loopback: Boolean = false) =
        LocalLinks.Interface(name, up, loopback, ipv4.toList())

    private val loopback = nic("lo", "127.0.0.1", loopback = true)
    private val mobileData = nic("rmnet_data0", "10.45.12.7")
    private val clat = nic("v4-rmnet_data0", "192.0.0.4")

    @Test
    fun mobileDataAloneIsNoTethering() {
        val tether = LocalLinks.tetherAddresses(listOf(loopback, mobileData, clat), setOf("rmnet_data0"))
        assertEquals(emptyList<String>(), tether)
    }

    @Test
    fun usbTetheringAndTheHotspotCountNextToMobileData() {
        val interfaces = listOf(
            loopback,
            mobileData,
            clat,
            nic("rndis0", "192.168.42.129"),
            nic("ncm0", "192.168.71.1"),
            nic("ap0", "192.168.188.84"),
            nic("bt-pan", "192.168.44.1"),
        )
        val tether = LocalLinks.tetherAddresses(interfaces, setOf("rmnet_data0"))
        assertEquals(listOf("192.168.188.84", "192.168.42.129", "192.168.44.1", "192.168.71.1"), tether)
    }

    @Test
    fun aWlanInterfaceCountsOnlyWhenItIsNotTheWifiNetwork() {
        val interfaces = listOf(nic("wlan0", "192.168.1.20"), nic("wlan1", "192.168.250.1"))
        assertEquals(listOf("192.168.250.1"), LocalLinks.tetherAddresses(interfaces, setOf("wlan0")))
        // Hotspot on the only Wi-Fi interface, with no Wi-Fi network joined.
        assertEquals(
            listOf("192.168.1.20", "192.168.250.1"),
            LocalLinks.tetherAddresses(interfaces, emptySet()),
        )
    }

    @Test
    fun downWifiDirectVpnAndPublicAddressesNeverCount() {
        val interfaces = listOf(
            nic("rndis0", "192.168.42.129", up = false),
            nic("p2p-wlan0-0", "192.168.49.1"),
            nic("tun0", "10.8.0.2"),
            nic("usb0", "100.64.3.2"),
            nic("eth0", "203.0.113.9"),
        )
        assertEquals(emptyList<String>(), LocalLinks.tetherAddresses(interfaces, setOf("tun0")))
    }

    @Test
    fun anInterfaceTheSystemReportsAsTetheredCountsWhateverItsName() {
        val interfaces = listOf(nic("vendor_ap7", "172.20.10.1"))
        assertEquals(emptyList<String>(), LocalLinks.tetherAddresses(interfaces, emptySet()))
        assertEquals(
            listOf("172.20.10.1"),
            LocalLinks.tetherAddresses(interfaces, emptySet(), tethered = setOf("vendor_ap7")),
        )
        // Even so, never one of the phone's own networks.
        assertEquals(
            emptyList<String>(),
            LocalLinks.tetherAddresses(interfaces, setOf("vendor_ap7"), tethered = setOf("vendor_ap7")),
        )
    }

    private val mobileNetwork = LocalLinks.SystemNetwork(iface = "rmnet_data0", ipv4 = listOf("10.45.12.7"))
    private val hotspot = nic("ap0", "192.168.188.84")

    @Test
    fun onlyTheHotspotItServesIsTheOwnHotspot() {
        val links = LocalLinks.classify(listOf(mobileNetwork), listOf(loopback, mobileData, hotspot))
        assertTrue(links.local)
        assertFalse(links.wifi)
        assertTrue("mobile data and the phone's hotspot (#1351)", links.onOwnHotspot)
    }

    @Test
    fun aVpnOnMobileDataStillLeavesTheOwnHotspot() {
        val vpn = LocalLinks.SystemNetwork(iface = "tun0", local = true, ipv4 = listOf("10.8.0.2"))
        val links = LocalLinks.classify(listOf(mobileNetwork, vpn), listOf(mobileData, nic("tun0", "10.8.0.2"), hotspot))
        assertTrue("a DNS filter running as a VPN", links.onOwnHotspot)
    }

    @Test
    fun wifiEthernetOrNoHotspotIsNotTheOwnHotspot() {
        val wifi = LocalLinks.SystemNetwork(iface = "wlan0", wifi = true, local = true, lan = true, ipv4 = listOf("192.168.1.20"))
        val ethernet = LocalLinks.SystemNetwork(iface = "eth0", local = true, lan = true, ipv4 = listOf("192.168.1.21"))
        val hotspotNic = nic("wlan1", "192.168.250.1")
        assertFalse(
            "sharing Wi-Fi: the PC may be on either",
            LocalLinks.classify(listOf(wifi), listOf(nic("wlan0", "192.168.1.20"), hotspotNic)).onOwnHotspot,
        )
        assertFalse(LocalLinks.classify(listOf(ethernet), listOf(nic("eth0", "192.168.1.21"), hotspot)).onOwnHotspot)
        assertFalse("mobile data alone", LocalLinks.classify(listOf(mobileNetwork), listOf(mobileData, clat)).onOwnHotspot)
        assertFalse(LocalLinks.classify(listOf(wifi), listOf(nic("wlan0", "192.168.1.20"))).onOwnHotspot)
        assertFalse("not checked yet", LocalLinks.UNKNOWN.onOwnHotspot)
    }

    @Test
    fun anAndroid15HotspotListedAsALocalNetworkIsStillTheOwnHotspot() {
        val listed = LocalLinks.SystemNetwork(iface = "ap0", localOnly = true, wifi = true, local = true, lan = true)
        assertTrue(LocalLinks.classify(listOf(mobileNetwork, listed), listOf(mobileData, hotspot)).onOwnHotspot)
    }

    @Test
    fun onlyADirectLinkRunsOverTheOwnHotspot() {
        val direct = Link.Online(relayed = false, usb = false, rttMs = 8u)
        assertTrue(LocalLinks.overOwnHotspot(direct, onOwnHotspot = true))
        assertFalse("the phone is on other networks too", LocalLinks.overOwnHotspot(direct, onOwnHotspot = false))
        listOf(
            Link.Online(relayed = true, usb = false, rttMs = 80u),
            Link.Online(relayed = false, usb = true, rttMs = 2u),
            Link.Online(relayed = false, usb = false, usbNetwork = true, rttMs = 2u),
            Link.Online(relayed = false, usb = false, bluetooth = true, rttMs = 60u),
            Link.Connecting,
            Link.Offline(null),
        ).forEach { assertFalse(it.toString(), LocalLinks.overOwnHotspot(it, onOwnHotspot = true)) }
    }

    @Test
    fun mdnsNamesNothingWithoutTethering() {
        assertEquals(emptyList<String>(), LocalLinks.mdnsAddresses(emptyList(), listOf("192.168.1.20")))
    }

    @Test
    fun mdnsRunsOnTetheringAndWifiWhileTetheringNeverElsewhere() {
        assertEquals(
            listOf("192.168.1.20", "192.168.42.129"),
            LocalLinks.mdnsAddresses(listOf("192.168.42.129"), listOf("192.168.1.20", "192.168.1.20")),
        )
    }

    @Test
    fun aWifiNumberedFromAPublicRangeKeepsItsMdnsWhileTethering() {
        // Wi-Fi and Ethernet addresses come already picked by transport; their range doesn't matter.
        assertEquals(
            listOf("134.136.20.15", "192.168.42.129"),
            LocalLinks.mdnsAddresses(listOf("192.168.42.129"), listOf("134.136.20.15")),
        )
    }

    @Test
    fun privateRanges() {
        listOf("10.0.0.1", "172.16.0.1", "172.31.255.255", "192.168.0.1").forEach {
            assertTrue(it, LocalLinks.isPrivateIpv4(it))
        }
        listOf(
            "172.15.0.1", "172.32.0.1", "192.169.0.1", "100.64.0.1", "192.0.0.4", "127.0.0.1",
            "8.8.8.8", "10.0.0", "10.0.0.256", "10.0.0.x", "fe80::1", "",
        ).forEach {
            assertFalse(it, LocalLinks.isPrivateIpv4(it))
        }
    }

    @Test
    fun networkChangeRechecksOnWifiOrAwayModeWithoutSignalMonitor() {
        val wifi = LocalLinks(local = true, mdnsAddresses = emptyList(), wifi = true)
        val vpnOnCellular = LocalLinks(local = true, mdnsAddresses = emptyList(), wifi = false)
        val mobileOnly = LocalLinks(local = false, mdnsAddresses = emptyList(), wifi = false)

        assertTrue(LocalLinks.shouldRecheckNetwork(wifi, awayMode = false, alreadyRechecked = false))
        assertFalse(LocalLinks.shouldRecheckNetwork(wifi, awayMode = false, alreadyRechecked = true))
        // A VPN app on mobile data counts as a local link, but must not wake reconnect loops
        // on every cellular link change while Away mode is off.
        assertFalse(LocalLinks.shouldRecheckNetwork(vpnOnCellular, awayMode = false, alreadyRechecked = false))
        assertTrue(LocalLinks.shouldRecheckNetwork(vpnOnCellular, awayMode = true, alreadyRechecked = false))
        assertFalse(LocalLinks.shouldRecheckNetwork(mobileOnly, awayMode = false, alreadyRechecked = false))
        assertTrue(LocalLinks.shouldRecheckNetwork(mobileOnly, awayMode = true, alreadyRechecked = false))
    }

    @Test
    fun resumeNudgesOnlyWhenAnOfflineReconnectingPeerCanBeReached() {
        assertTrue(
            LocalLinks.shouldNudgeOnResume(
                hasOfflineReconnectingPeer = true,
                hasNetwork = true,
                awayMode = false,
                usbOnly = false,
                dialingPaused = false,
            ),
        )
        assertTrue(
            LocalLinks.shouldNudgeOnResume(
                hasOfflineReconnectingPeer = true,
                hasNetwork = false,
                awayMode = true,
                usbOnly = false,
                dialingPaused = false,
            ),
        )
        assertFalse(
            LocalLinks.shouldNudgeOnResume(
                hasOfflineReconnectingPeer = false,
                hasNetwork = true,
                awayMode = true,
                usbOnly = false,
                dialingPaused = false,
            ),
        )
        assertFalse(
            LocalLinks.shouldNudgeOnResume(
                hasOfflineReconnectingPeer = true,
                hasNetwork = true,
                awayMode = true,
                usbOnly = true,
                dialingPaused = false,
            ),
        )
        assertFalse(
            LocalLinks.shouldNudgeOnResume(
                hasOfflineReconnectingPeer = true,
                hasNetwork = true,
                awayMode = false,
                usbOnly = false,
                dialingPaused = true,
            ),
        )
        assertFalse(
            LocalLinks.shouldNudgeOnResume(
                hasOfflineReconnectingPeer = true,
                hasNetwork = false,
                awayMode = false,
                usbOnly = false,
                dialingPaused = false,
            ),
        )
    }

    @Test
    fun localNetworkHotspotOnAndroid15PlusStillBindsMdnsOnHotspot() {
        val networks = listOf(
            LocalLinks.SystemNetwork(iface = "rmnet1", ipv4 = listOf("10.140.218.149")),
            LocalLinks.SystemNetwork(iface = "tun0", local = true, ipv4 = listOf("100.90.88.115")),
            LocalLinks.SystemNetwork(
                iface = "wlan1",
                localOnly = true,
                wifi = true,
                local = true,
                lan = true,
                ipv4 = listOf("10.93.157.144"),
            ),
        )
        val interfaces = listOf(
            loopback,
            nic("rmnet1", "10.140.218.149"),
            nic("tun0", "100.90.88.115"),
            nic("wlan1", "10.93.157.144"),
        )

        val links = LocalLinks.classify(networks, interfaces)
        assertEquals(
            LocalLinks(
                local = true,
                mdnsAddresses = listOf("10.93.157.144"),
                wifi = false,
                onOwnHotspot = true,
                hotspotAddresses = listOf("10.93.157.144"),
            ),
            links,
        )
    }

    @Test
    fun localNetworkHotspotWithoutVpnCountsAsLocalAndIsNotJoinedWifi() {
        val networks = listOf(
            LocalLinks.SystemNetwork(iface = "rmnet1", ipv4 = listOf("10.140.218.149")),
            LocalLinks.SystemNetwork(
                iface = "wlan1",
                localOnly = true,
                wifi = true,
                local = true,
                lan = true,
                ipv4 = listOf("10.93.157.144"),
            ),
        )
        val interfaces = listOf(loopback, nic("rmnet1", "10.140.218.149"), nic("wlan1", "10.93.157.144"))

        val links = LocalLinks.classify(networks, interfaces)
        assertEquals(
            LocalLinks(
                local = true,
                mdnsAddresses = listOf("10.93.157.144"),
                wifi = false,
                onOwnHotspot = true,
                hotspotAddresses = listOf("10.93.157.144"),
            ),
            links,
        )
    }

    @Test
    fun localNetworkHotspotAlongsideJoinedWifiBindsMdnsOnBoth() {
        val networks = listOf(
            LocalLinks.SystemNetwork(
                iface = "wlan0",
                wifi = true,
                local = true,
                lan = true,
                ipv4 = listOf("192.168.1.20"),
            ),
            LocalLinks.SystemNetwork(
                iface = "wlan1",
                localOnly = true,
                wifi = true,
                local = true,
                lan = true,
                ipv4 = listOf("10.93.157.144"),
            ),
        )
        val interfaces = listOf(loopback, nic("wlan0", "192.168.1.20"), nic("wlan1", "10.93.157.144"))

        val links = LocalLinks.classify(networks, interfaces)
        assertEquals(
            LocalLinks(
                local = true,
                mdnsAddresses = listOf("10.93.157.144", "192.168.1.20"),
                wifi = true,
                // Not the Wi-Fi it shares: a PC there is on that network as any other.
                hotspotAddresses = listOf("10.93.157.144"),
            ),
            links,
        )
    }

    @Test
    fun localNetworkWifiDirectDoesNotCountAsHotspotOrJoinedWifi() {
        val networks = listOf(
            LocalLinks.SystemNetwork(iface = "rmnet1", ipv4 = listOf("10.140.218.149")),
            LocalLinks.SystemNetwork(
                iface = "p2p-wlan0-0",
                localOnly = true,
                wifi = true,
                local = true,
                lan = true,
                ipv4 = listOf("192.168.49.1"),
            ),
        )
        val interfaces = listOf(loopback, nic("rmnet1", "10.140.218.149"), nic("p2p-wlan0-0", "192.168.49.1"))

        val links = LocalLinks.classify(networks, interfaces)
        assertEquals(
            LocalLinks(local = false, mdnsAddresses = emptyList(), wifi = false),
            links,
        )
    }

    @Test
    fun localNetworkUsbAndCustomTetheredInterfacesStillBindMdns() {
        val networks = listOf(
            LocalLinks.SystemNetwork(iface = "rmnet1", ipv4 = listOf("10.140.218.149")),
            LocalLinks.SystemNetwork(iface = "ncm0", localOnly = true, local = true, lan = true, ipv4 = listOf("192.168.71.1")),
            LocalLinks.SystemNetwork(iface = "vendor_ap7", localOnly = true, wifi = true, local = true, lan = true, ipv4 = listOf("172.20.10.1")),
        )
        val interfaces = listOf(
            loopback,
            nic("rmnet1", "10.140.218.149"),
            nic("ncm0", "192.168.71.1"),
            nic("vendor_ap7", "172.20.10.1"),
        )

        val links = LocalLinks.classify(networks, interfaces, tethered = setOf("vendor_ap7"))
        assertEquals(
            LocalLinks(
                local = true,
                mdnsAddresses = listOf("172.20.10.1", "192.168.71.1"),
                wifi = false,
                onOwnHotspot = true,
                hotspotAddresses = listOf("172.20.10.1", "192.168.71.1"),
            ),
            links,
        )
    }
}
