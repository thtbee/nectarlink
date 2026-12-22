// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.fail
import org.junit.Test
import java.io.IOException
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/** The helper's listener and the app's connections to it, over real sockets on 127.0.0.1. */
class HelperDoorTest {
    private val token = "0123456789abcdef".repeat(3)
    private val served = LinkedBlockingQueue<String>()
    private val open = mutableListOf<AutoCloseable>()

    @After
    fun closeAll() = open.asReversed().forEach { runCatching { it.close() } }

    private fun listener() = ServerSocket(0, 32, Loopback.V4).also { open += it }

    private fun helper(withToken: String = token, door: (ServerSocket) -> HelperDoor = { door(it, withToken) }): Int {
        val server = listener()
        thread(isDaemon = true) { door(server).run() }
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
            open += it
            it.soTimeout = 5_000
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

    @Test
    fun severalConnectionsAreServedAtOnce() {
        val port = helper()
        repeat(12) { connect(port, "A") }
        repeat(12) { assertEquals("A", served()) }
    }
}
