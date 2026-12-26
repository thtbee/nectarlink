// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

class LinkShapeTest {
    private fun shape(
        addresses: List<String> = listOf("192.168.1.20/24", "fe80::1c2b:3cff:fe4d:5e6f/64", "2001:db8::20/64"),
        dns: List<String> = listOf("192.168.1.1"),
        network: String = "101",
        iface: String? = "wlan0",
        defaultRoute: Boolean = true,
    ) = LinkShape.of(network, iface, addresses, dns, defaultRoute)

    @Test
    fun theSameNetworkReportedAgainIsNoChange() {
        // What an IPv6 router renewing an address's lifetime looks like once the
        // lifetimes are left out: the same addresses, maybe in another order.
        val reordered = shape(addresses = listOf("2001:db8::20/64", "192.168.1.20/24", "fe80::1c2b:3cff:fe4d:5e6f/64"))
        assertEquals(shape(), reordered)
    }

    @Test
    fun whatMattersToReachingAPcIsAChange() {
        assertNotEquals("a new address", shape(), shape(addresses = listOf("192.168.1.21/24")))
        assertNotEquals("a new IPv6 address", shape(), shape(addresses = listOf("192.168.1.20/24", "2001:db8::77/64")))
        assertNotEquals("new DNS servers", shape(), shape(dns = listOf("1.1.1.1")))
        assertNotEquals("another network", shape(), shape(network = "102"))
        assertNotEquals("another interface", shape(), shape(iface = "eth0"))
        assertNotEquals("no way out yet, right after joining", shape(), shape(defaultRoute = false))
    }
}
