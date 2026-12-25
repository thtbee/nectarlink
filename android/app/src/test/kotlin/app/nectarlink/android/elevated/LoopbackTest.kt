// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.fail
import org.junit.Test
import java.net.BindException
import java.net.Inet6Address
import java.net.InetAddress
import java.net.ServerSocket

/** The helper listens, and the app connects, on 127.0.0.1 when the phone has no ::1 (#1250). */
class LoopbackTest {
    /** Binds like a phone with no IPv6 loopback: `::1` can't be assigned. */
    private val noIpv6: (InetAddress) -> ServerSocket = { address ->
        if (address is Inet6Address) {
            throw BindException("bind failed: EADDRNOTAVAIL (Cannot assign requested address)")
        }
        ServerSocket(0, 8, address)
    }

    @Test
    fun androidsLoopbackComesFirstThenTheOtherFamily() {
        assertEquals(listOf(Loopback.V6, Loopback.V4), Loopback.candidates(Loopback.V6))
        assertEquals(listOf(Loopback.V4, Loopback.V6), Loopback.candidates(Loopback.V4))
    }

    @Test
    fun theHelperListensOn127001WhenThePhoneHasNoIpv6Loopback() {
        Loopback.listen(8, Loopback.candidates(Loopback.V6), noIpv6).use { server ->
            assertEquals(Loopback.V4, server.inetAddress)
        }
    }

    @Test
    fun theHelperKeepsIpv6WhenItWorks() {
        val tried = mutableListOf<InetAddress>()
        // Stands in for a working ::1 (a test machine may not have one either).
        Loopback.listen(8, Loopback.candidates(Loopback.V6)) { tried += it; ServerSocket(0, 8, Loopback.V4) }.close()
        assertEquals(listOf(Loopback.V6), tried)
    }

    @Test
    fun cantListenOnlyWhenNeitherCanBeBound() {
        try {
            Loopback.listen(8, Loopback.candidates(Loopback.V6)) { throw BindException("no $it") }
            fail("binding nowhere should fail")
        } catch (e: BindException) {
            assertEquals("no ${Loopback.V6}", e.message)
            assertEquals(1, e.suppressed.size)
        }
    }

    @Test
    fun theAppReachesAHelperOnlyOn127001() {
        Loopback.listen(8, Loopback.candidates(Loopback.V6), noIpv6).use { server ->
            Loopback.connect(server.localPort, 2_000, Loopback.candidates(Loopback.V6)).use { socket ->
                assertEquals(Loopback.V4, socket.inetAddress)
            }
        }
    }
}
