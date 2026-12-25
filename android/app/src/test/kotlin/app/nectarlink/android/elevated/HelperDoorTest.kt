// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import java.io.IOException
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketException
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread

/** The helper's listener and the app's connections to it, over real sockets on 127.0.0.1. */
class HelperDoorTest {
    private val token = "0123456789abcdef".repeat(3)
    private val served = LinkedBlockingQueue<String>()
    private val sockets = java.util.concurrent.CopyOnWriteArrayList<AutoCloseable>()

    @After
    fun closeAll() = sockets.forEach { runCatching { it.close() } }

    private fun listener() = ServerSocket(0, 32, Loopback.V4).also { sockets += it }

    private fun helper(withToken: String = token, make: (ServerSocket) -> HelperDoor = { door(it, withToken) }): Int {
        val server = listener()
        thread(isDaemon = true) { make(server).run() }
        return server.localPort
    }

    /** Serves by noting the first line and answering it, then each line after it. */
    private fun door(server: ServerSocket, withToken: String) =
        HelperDoor(server, withToken, log = {}) { client, reader, first ->
            var line: String? = first
            while (line != null) {
                served += line
                client.getOutputStream().apply {
                    write("got $line\n".toByteArray())
                    flush()
                }
                line = reader.readLine()
            }
        }

    private fun connect(port: Int, request: String, withToken: String = token): Socket =
        HelperProof.open(port, withToken, request, 3_000, listOf(Loopback.V4)).also {
            sockets += it
            it.soTimeout = 5_000
        }

    /** The helper closed [socket] without a word: the end of the stream, or a reset for what it didn't read. */
    private fun assertClosed(socket: Socket) {
        socket.soTimeout = 5_000
        val read = try {
            socket.getInputStream().read()
        } catch (_: SocketException) {
            -1
        }
        assertEquals(-1, read)
    }

    private fun served(): String? = served.poll(5, TimeUnit.SECONDS)

    @Test
    fun theAppsConnectionIsServedItsFirstLineAndTheOnesAfter() {
        val socket = connect(helper(), "MANAGE stop org.example.app")
        assertEquals("MANAGE stop org.example.app", served())
        val answers = socket.getInputStream().bufferedReader()
        assertEquals("got MANAGE stop org.example.app", answers.readLine())
        socket.getOutputStream().apply {
            write("K 66\n".toByteArray())
            flush()
        }
        assertEquals("K 66", served())
        assertEquals("got K 66", answers.readLine())
    }

    @Test
    fun aHelperStartedWithAnotherTokenIsNotOurs() {
        val port = helper(withToken = "f".repeat(48))
        try {
            connect(port, "H")
            fail("another helper was taken for ours")
        } catch (_: IOException) {
        }
        assertNull(served.poll(300, TimeUnit.MILLISECONDS))
    }

    /** Passes connections to [to], both ways, noting what the connecting side sent. */
    private fun passOn(to: Int, sent: StringBuffer): Int {
        val between = listener()
        thread(isDaemon = true) {
            while (true) {
                val near = runCatching { between.accept() }.getOrNull() ?: break
                val far = Socket(Loopback.V4, to)
                sockets += near
                sockets += far
                fun copy(from: Socket, into: Socket, note: Boolean) = thread(isDaemon = true) {
                    runCatching {
                        val buffer = ByteArray(1024)
                        while (true) {
                            val n = from.getInputStream().read(buffer)
                            if (n < 0) break
                            if (note) sent.append(String(buffer, 0, n))
                            into.getOutputStream().write(buffer, 0, n)
                            into.getOutputStream().flush()
                        }
                    }
                    runCatching { into.close() }
                }
                copy(near, far, note = true)
                copy(far, near, note = false)
            }
        }
        return between.localPort
    }

    @Test
    fun aConnectionThatGoesThroughAnotherListenerIsNotTheHelpers() {
        val sent = StringBuffer()
        val port = passOn(helper(), sent)
        try {
            connect(port, "MANAGE stop org.example.app")
            fail("a connection that ends elsewhere was taken for the helper's")
        } catch (_: IOException) {
        }
        assertNull(served.poll(300, TimeUnit.MILLISECONDS))
        assertFalse(sent.contains(token))
        assertFalse(sent.contains("MANAGE"))
    }

    @Test
    fun theTokenItselfIsNeverSentNorTaken() {
        val port = helper()
        Socket(Loopback.V4, port).use { socket ->
            sockets += socket
            socket.getOutputStream().write("$token\nH\n".toByteArray())
            assertClosed(socket)
        }
        assertNull(served.poll(300, TimeUnit.MILLISECONDS))
    }

    @Test
    fun aFirstLineOtherThanTheOneSignedForIsNotServed() {
        val port = helper()
        Socket(Loopback.V4, port).use { socket ->
            sockets += socket
            socket.soTimeout = 5_000
            val reader = socket.getInputStream().bufferedReader()
            val mine = HelperProof.nonce()
            socket.getOutputStream().write("${HelperProof.HELLO}$mine\n".toByteArray())
            val (theirs, _) = reader.readLine().removePrefix(HelperProof.HELPER).split(' ')
            val ends = HelperProof.ends(socket.inetAddress, socket.port, socket.localAddress, socket.localPort)
            val answer = HelperProof.answer(token, HelperProof.APP, ends, mine, theirs, "A")
            socket.getOutputStream().write("${HelperProof.APP}$answer H\n".toByteArray())
            assertNull(reader.readLine())
        }
        assertNull(served.poll(300, TimeUnit.MILLISECONDS))
    }

    /** What a helper from an earlier install does with a first line that isn't its token. */
    @Test
    fun aHelperFromAnEarlierInstallIsToldNothing() {
        val old = listener()
        val got = LinkedBlockingQueue<String>()
        thread(isDaemon = true) {
            old.accept().use { client -> got += client.getInputStream().bufferedReader().readLine().orEmpty() }
        }
        try {
            connect(old.localPort, "H")
            fail("a helper that can't say it's ours was taken for it")
        } catch (_: IOException) {
        }
        val line = got.poll(5, TimeUnit.SECONDS).orEmpty()
        assertTrue(line.startsWith(HelperProof.HELLO))
        assertFalse(line.contains(token))
    }

    @Test
    fun connectionsThatNeverSignInDontKeepTheAppOut() {
        val port = helper()
        repeat(24) { sockets += Socket(Loopback.V4, port) }
        connect(port, "H")
        assertEquals("H", served())
    }

    @Test
    fun signingInHasOneTimeLimitHoweverItTricklesIn() {
        val port = helper { server -> HelperDoor(server, token, signInMs = 400, log = {}) { _, _, first -> served += first } }
        val socket = Socket(Loopback.V4, port)
        sockets += socket
        thread(isDaemon = true) {
            // Each byte well within the limit, all of them well past it.
            runCatching {
                repeat(200) {
                    socket.getOutputStream().write('a'.code)
                    Thread.sleep(50)
                }
            }
        }
        assertClosed(socket)
    }

    @Test
    fun aHelperThatClosesTheConnectionIsntLookedForElsewhere() {
        val busy = listener()
        val taken = AtomicInteger()
        thread(isDaemon = true) {
            while (true) {
                val client = runCatching { busy.accept() }.getOrNull() ?: break
                taken.incrementAndGet()
                client.close()
            }
        }
        try {
            HelperProof.open(busy.localPort, token, "H", 2_000, listOf(Loopback.V4, Loopback.V4)).close()
            fail("a closed connection was taken for the helper's")
        } catch (_: IOException) {
        }
        assertEquals(1, taken.get())
    }

    @Test
    fun severalConnectionsAreServedAtOnce() {
        val port = helper()
        repeat(12) { connect(port, "A") }
        repeat(12) { assertEquals("A", served()) }
    }
}
