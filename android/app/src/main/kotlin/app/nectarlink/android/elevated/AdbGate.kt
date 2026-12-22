// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import java.io.Closeable
import java.io.DataInputStream
import java.io.IOException
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import kotlin.concurrent.thread

/**
 * One adb connection to [target] on this phone, through [port]: it goes on
 * only when what answers asks for TLS, as wireless debugging always does. The
 * adb library itself also takes plain adb, where it would sign what it's
 * given; through here it never sees such an answer, just a closed connection.
 */
internal class AdbGate(private val target: Int) : Closeable {
    private val host = InetAddress.getByName(LoopbackAdb.HOST)
    private val server = ServerSocket(0, 1, host).apply { soTimeout = WAIT_MS }
    @Volatile private var near: Socket? = null
    @Volatile private var far: Socket? = null

    /** Where the library connects instead of [target]. */
    val port: Int get() = server.localPort

    /** Waits for the one connection, on a thread of its own, and passes it on. */
    fun start() {
        thread(isDaemon = true, name = "adb-gate") {
            try {
                val library = server.use { it.accept() }
                near = library
                val adbd = Socket()
                far = adbd
                adbd.connect(InetSocketAddress(host, target), WAIT_MS)
                library.tcpNoDelay = true
                adbd.tcpNoDelay = true
                thread(isDaemon = true, name = "adb-gate-out") { passOut(library, adbd) }
                adbd.soTimeout = WAIT_MS
                val answer = ByteArray(LoopbackAdb.HEADER_BYTES)
                DataInputStream(adbd.getInputStream()).readFully(answer)
                if (LoopbackAdb.asksForTls(answer)) {
                    adbd.soTimeout = 0
                    library.getOutputStream().write(answer)
                    passIn(adbd, library)
                }
            } catch (_: IOException) {
            } finally {
                close()
            }
        }
    }

    private fun passIn(adbd: Socket, library: Socket) {
        val buffer = ByteArray(BUFFER_BYTES)
        while (true) {
            val n = adbd.getInputStream().read(buffer)
            if (n < 0) return
            library.getOutputStream().write(buffer, 0, n)
        }
    }

    private fun passOut(library: Socket, adbd: Socket) {
        val buffer = ByteArray(BUFFER_BYTES)
        while (true) {
            val n = runCatching { library.getInputStream().read(buffer) }.getOrDefault(-1)
            if (n < 0) return close()
            // adbd closed its end: what it said last (that it doesn't know this phone) still goes in.
            if (runCatching { adbd.getOutputStream().write(buffer, 0, n) }.isFailure) return
        }
    }

    override fun close() {
        runCatching { server.close() }
        runCatching { near?.close() }
        runCatching { far?.close() }
    }

    private companion object {
        const val WAIT_MS = 5_000
        const val BUFFER_BYTES = 16 * 1024
    }
}
