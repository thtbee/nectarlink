// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import java.io.IOException
import java.net.Inet4Address
import java.net.Inet6Address
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketTimeoutException

/**
 * This phone's loopback, for the helper and the app's connections to it.
 *
 * On Android `InetAddress.getLoopbackAddress()` is `::1`, and some phones have
 * no IPv6 loopback: binding there fails with EADDRNOTAVAIL (#1250). So `::1`
 * comes first, as before, and `127.0.0.1` next. Clients try the same order,
 * so they reach the helper on whichever one it got.
 */
internal object Loopback {
    val V6: InetAddress = Inet6Address.getByAddress("localhost", ByteArray(16).also { it[15] = 1 })
    val V4: InetAddress = Inet4Address.getByAddress("localhost", byteArrayOf(127, 0, 0, 1))

    /** The addresses to try, in order: [first] (the platform's loopback), then whichever of `::1` and `127.0.0.1` it isn't. */
    fun candidates(first: InetAddress = InetAddress.getLoopbackAddress()): List<InetAddress> =
        listOf(first, V6, V4).distinctBy { it.address.toList() }

    /**
     * [attempt] on each of [addresses] in turn; the first that works wins.
     * When none does, throws the first failure, with the others suppressed on it.
     */
    fun <T> firstThatWorks(addresses: List<InetAddress>, attempt: (InetAddress) -> T): T {
        var failure: Exception? = null
        for (address in addresses) {
            try {
                return attempt(address)
            } catch (e: Exception) {
                failure?.addSuppressed(e) ?: run { failure = e }
            }
        }
        throw failure ?: IOException("no loopback address to try")
    }

    /** A listener on a free port on the first of [addresses] that can be bound. */
    fun listen(
        backlog: Int,
        addresses: List<InetAddress> = candidates(),
        bind: (InetAddress) -> ServerSocket = { ServerSocket(0, backlog, it) },
    ): ServerSocket = firstThatWorks(addresses, bind)

    /**
     * A connection to [port] on the first of [addresses] that takes it. Only
     * one where nothing listens, or that the phone doesn't have, leads to the
     * next: one that doesn't answer within [timeoutMs] is there but busy.
     */
    fun connect(port: Int, timeoutMs: Int, addresses: List<InetAddress> = candidates()): Socket {
        var failure: IOException? = null
        for (address in addresses) {
            val socket = Socket()
            try {
                socket.connect(InetSocketAddress(address, port), timeoutMs)
                return socket
            } catch (e: IOException) {
                runCatching { socket.close() }
                failure?.addSuppressed(e) ?: run { failure = e }
                if (e is SocketTimeoutException) break
            }
        }
        throw failure ?: IOException("no loopback address to try")
    }
}
