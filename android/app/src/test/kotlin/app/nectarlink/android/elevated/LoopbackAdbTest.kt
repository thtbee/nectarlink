// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import io.github.muntashirakon.adb.AdbPairingRequiredException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.DataInputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.concurrent.thread

class LoopbackAdbTest {
    private companion object {
        const val STLS = 0x534c5453
        const val AUTH = 0x48545541
        const val CNXN = 0x4e584e43
    }

    private fun header(command: Int, magic: Int = command.inv()): ByteArray =
        ByteBuffer.allocate(24).order(ByteOrder.LITTLE_ENDIAN)
            .putInt(command).putInt(0).putInt(0).putInt(0).putInt(0).putInt(magic)
            .array()

    @Test
    fun helloIsAnAdbConnectMessage() {
        val hello = LoopbackAdb.hello()
        val fields = ByteBuffer.wrap(hello).order(ByteOrder.LITTLE_ENDIAN)
        assertEquals("CNXN", String(hello, 0, 4, Charsets.US_ASCII))
        assertEquals(fields.getInt(0).inv(), fields.getInt(20))
        assertEquals(hello.size - 24, fields.getInt(12))
        assertEquals("host::\u0000", String(hello, 24, hello.size - 24, Charsets.US_ASCII))
    }

    @Test
    fun onlyWirelessDebuggingsReplyCounts() {
        assertTrue(LoopbackAdb.asksForTls(header(STLS)))
        assertFalse(LoopbackAdb.asksForTls(header(AUTH)))
        assertFalse(LoopbackAdb.asksForTls(header(CNXN)))
        assertFalse(LoopbackAdb.asksForTls(header(STLS, magic = 0)))
        assertFalse(LoopbackAdb.asksForTls("HTTP/1.1 400 Bad Request\r\n".toByteArray()))
        assertFalse(LoopbackAdb.asksForTls(ByteArray(3)))
    }

    /** A loopback server on a port in the range adbd uses, answering each client with [reply]. */
    private fun server(reply: ByteArray): ServerSocket {
        val socket = (40_000..50_000).asSequence()
            .mapNotNull { runCatching { ServerSocket(it, 4, InetAddress.getByName(LoopbackAdb.HOST)) }.getOrNull() }
            .first()
        thread(isDaemon = true) {
            while (!socket.isClosed) {
                val client = runCatching { socket.accept() }.getOrNull() ?: break
                client.use {
                    runCatching {
                        DataInputStream(it.getInputStream()).readFully(ByteArray(LoopbackAdb.hello().size))
                        it.getOutputStream().write(reply)
                        it.getOutputStream().flush()
                    }
                }
            }
        }
        return socket
    }

    @Test
    fun findsEveryPortThatAnswersLikeWirelessDebugging() = runBlocking {
        server(header(STLS)).use { one ->
            server(header(STLS)).use { two ->
                server(header(AUTH)).use { plain ->
                    server("HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n".toByteArray()).use { other ->
                        val ports = listOf(other.localPort, one.localPort, plain.localPort, two.localPort)
                        assertEquals(listOf(one.localPort, two.localPort), LoopbackAdb.connectPorts(ports))
                        assertTrue(LoopbackAdb.openPorts().containsAll(ports))
                    }
                }
            }
        }
    }

    @Test
    fun thePhonesOwnIsFoundBehindOthersThatAnswerTheSame() = runBlocking {
        val tried = mutableListOf<Int>()
        assertTrue(LoopbackAdb.firstThatIs(listOf(1, 2, 3, 4)) { port ->
            tried += port
            if (port == 1) throw AdbPairingRequiredException("pair again")
            port == 3
        })
        assertEquals(listOf(1, 2, 3), tried)
        assertFalse(LoopbackAdb.firstThatIs(listOf(1, 2)) { false })
    }

    @Test(expected = AdbPairingRequiredException::class)
    fun aForgottenPairingIsToldWhenNoPortWorks() {
        runBlocking {
            LoopbackAdb.firstThatIs(listOf(1, 2)) { port -> if (port == 1) throw AdbPairingRequiredException("pair again") else false }
        }
    }

    /** A hello sent through an [AdbGate] to a server that answers with [reply], and what came back. */
    private fun throughTheGate(reply: ByteArray): ByteArray = server(reply).use { target ->
        AdbGate(target.localPort).use { gate ->
            gate.start()
            Socket(LoopbackAdb.HOST, gate.port).use { socket ->
                socket.soTimeout = 5_000
                socket.getOutputStream().write(LoopbackAdb.hello())
                runCatching { socket.getInputStream().readBytes() }.getOrDefault(ByteArray(0))
            }
        }
    }

    @Test
    fun onlyAnAnswerThatAsksForTlsReachesTheAdbLibrary() {
        assertArrayEquals(header(STLS), throughTheGate(header(STLS)))
        assertEquals(0, throughTheGate(header(AUTH)).size)
        assertEquals(0, throughTheGate(header(CNXN)).size)
    }

    @Test
    fun `a port that never answers doesn't hide the one that pairs`() = runBlocking {
        val never = java.util.concurrent.CountDownLatch(1)
        val paired = LoopbackAdb.anySucceeds(listOf(1, 2), 5_000) { port ->
            if (port == 1) never.await()
            port == 2
        }
        never.countDown()
        assertTrue(paired)
    }

    @Test
    fun `pairing fails as soon as every port has said no`() = runBlocking {
        val started = System.currentTimeMillis()
        assertFalse(LoopbackAdb.anySucceeds(listOf(1, 2), 5_000) { false })
        assertTrue(System.currentTimeMillis() - started < 4_000)
    }

    @Test
    fun `pairing gives up when no port answers in time`() = runBlocking {
        val never = java.util.concurrent.CountDownLatch(1)
        assertFalse(LoopbackAdb.anySucceeds(listOf(1), 100) { never.await(); true })
        never.countDown()
    }
}
