// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayOutputStream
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
    fun onlyAReplyAskingForTlsCounts() {
        assertTrue(LoopbackAdb.asksForTls(header(STLS))) // wireless debugging always wants TLS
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
                        DataInputStream(it.getInputStream()).readFully(ByteArray(24))
                        it.getOutputStream().write(reply)
                        it.getOutputStream().flush()
                    }
                }
            }
        }
        return socket
    }

    @Test
    fun findsTheServerThatAnswersLikeAdbd() = runBlocking {
        server(header(STLS)).use { adbd ->
            server("HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n".toByteArray()).use { other ->
                assertEquals(adbd.localPort, LoopbackAdb.connectPort(listOf(other.localPort, adbd.localPort)))
                assertNull(LoopbackAdb.connectPort(listOf(other.localPort)))
                assertTrue(LoopbackAdb.openPorts().containsAll(listOf(adbd.localPort, other.localPort)))
            }
        }
    }

    @Test
    fun aServerThatSkipsTlsIsNotTakenForAdbd() = runBlocking {
        server(header(STLS)).use { adbd ->
            server(header(AUTH)).use { auth ->
                server(header(CNXN)).use { plain ->
                    assertEquals(adbd.localPort, LoopbackAdb.connectPort(listOf(auth.localPort, plain.localPort, adbd.localPort)))
                    assertNull(LoopbackAdb.connectPort(listOf(auth.localPort, plain.localPort)))
                }
            }
        }
    }

    /**
     * A loopback server that reads one hello, answers [reply], then waits for
     * the other side to close (so nothing it sent is cut off by a reset).
     */
    private fun answerOnce(reply: ByteArray): ServerSocket {
        val server = ServerSocket(0, 1, InetAddress.getByName(LoopbackAdb.HOST))
        thread(isDaemon = true) {
            val client = runCatching { server.accept() }.getOrNull() ?: return@thread
            client.use {
                runCatching {
                    DataInputStream(it.getInputStream()).readFully(ByteArray(LoopbackAdb.hello().size))
                    it.getOutputStream().write(reply)
                    it.getOutputStream().flush()
                    it.shutdownOutput()
                    it.getInputStream().readBytes()
                }
            }
        }
        return server
    }

    /** Connects through [LoopbackAdb.tlsOnly] to [port], says hello, and returns all that comes back. */
    private fun throughRelay(port: Int): ByteArray = Socket(LoopbackAdb.HOST, LoopbackAdb.tlsOnly(port)).use { socket ->
        socket.soTimeout = 5_000
        socket.getOutputStream().write(LoopbackAdb.hello())
        socket.getOutputStream().flush()
        val received = ByteArrayOutputStream()
        runCatching {
            val buffer = ByteArray(256)
            while (true) {
                val n = socket.getInputStream().read(buffer)
                if (n < 0) break
                received.write(buffer, 0, n)
            }
        }
        received.toByteArray()
    }

    @Test
    fun theRelayPassesOnAdbdOnceItAsksForTls() {
        val after = "tls".toByteArray()
        answerOnce(header(STLS) + after).use { adbd ->
            assertArrayEquals(header(STLS) + after, throughRelay(adbd.localPort))
        }
    }

    @Test
    fun theRelayPassesNothingOnFromAServerThatSkipsTls() {
        for (command in listOf(CNXN, AUTH)) {
            answerOnce(header(command) + "device::".toByteArray()).use { other ->
                assertEquals("command $command", 0, throughRelay(other.localPort).size)
            }
        }
    }

    @Test
    fun theRelayPassesNothingOnFromAServerThatIsntAdb() {
        answerOnce("HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n".toByteArray()).use { other ->
            assertEquals(0, throughRelay(other.localPort).size)
        }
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
