// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import java.io.BufferedReader
import java.io.FilterInputStream
import java.io.IOException
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketTimeoutException
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.SynchronousQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit

/**
 * The helper's listener: takes connections on [server], lets each one sign in
 * ([HelperProof.admit]) and hands the ones that did to [serve] with their first
 * line. Signing in has a time limit for the whole of it ([signInMs]) and room
 * of its own: at most [maxSigningIn] at once, where a newcomer takes the place
 * of the one that has been at it longest. So connections that never finish
 * can't keep the app from its helper. Ones that keep coming without a pause
 * can still push it out before it's through: the app tries again then.
 */
internal class HelperDoor(
    private val server: ServerSocket,
    private val token: String,
    private val maxSigningIn: Int = MAX_SIGNING_IN,
    maxServed: Int = MAX_SERVED,
    private val signInMs: Long = SIGN_IN_MS,
    private val log: (String) -> Unit = { System.err.println(it) },
    private val serve: (client: Socket, reader: BufferedReader, first: String) -> Unit,
) {
    private val signingIn = ArrayDeque<Socket>()
    private val signInPool = Executors.newCachedThreadPool { r -> Thread(r, "nectarlink-sign-in").apply { isDaemon = true } }
    private val servedPool = ThreadPoolExecutor(0, maxServed, 60L, TimeUnit.SECONDS, SynchronousQueue()) { r ->
        Thread(r, "nectarlink-input-client")
    }

    /** Takes connections until [server] is closed. */
    fun run() {
        while (!server.isClosed) {
            val client = try {
                server.accept()
            } catch (_: IOException) {
                // No file descriptors left, say: that passes, but not by asking again at once.
                if (!server.isClosed) Thread.sleep(ACCEPT_RETRY_MS)
                continue
            }
            val oldest = synchronized(signingIn) {
                signingIn.addLast(client)
                if (signingIn.size > maxSigningIn) signingIn.removeFirst() else null
            }
            oldest?.let { runCatching { it.close() } }
            signInPool.execute { signIn(client) }
        }
    }

    private fun signIn(client: Socket) {
        val signedIn = runCatching {
            client.tcpNoDelay = true
            val input = TimedInput(client, signInMs)
            val reader = input.bufferedReader()
            HelperProof.admit(client, token, reader)?.let { first -> Triple(input, reader, first) }
        }.getOrNull()
        // Not there any more: its place was taken, and its socket is closed.
        val stillHere = synchronized(signingIn) { signingIn.remove(client) }
        if (signedIn == null || !stillHere) {
            runCatching { client.close() }
            return
        }
        val (input, reader, first) = signedIn
        try {
            input.noLimit()
            servedPool.execute {
                // One connection failing (an Android audio bug, #518) must
                // not take the helper, and so input and mirroring, with it.
                runCatching { client.use { serve(client, reader, first) } }.onFailure { log("connection failed: $it") }
            }
        } catch (_: RejectedExecutionException) {
            runCatching { client.close() }
        } catch (_: IOException) {
            runCatching { client.close() }
        }
    }

    companion object {
        /** How long signing in may take, from the connection to the first line. */
        const val SIGN_IN_MS = 3_000L
        const val MAX_SIGNING_IN = 8
        const val MAX_SERVED = 16
        const val ACCEPT_RETRY_MS = 200L
    }
}

/**
 * [socket]'s input with one time limit over everything read from it, however
 * it trickles in, until [noLimit].
 */
internal class TimedInput(private val socket: Socket, limitMs: Long) : FilterInputStream(socket.getInputStream()) {
    @Volatile private var until: Long? = System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(limitMs)

    override fun read(): Int {
        limitNextRead()
        return super.read()
    }

    override fun read(b: ByteArray, off: Int, len: Int): Int {
        limitNextRead()
        return super.read(b, off, len)
    }

    /** From here on, reads wait for as long as it takes. */
    fun noLimit() {
        until = null
        socket.soTimeout = 0
    }

    private fun limitNextRead() {
        val left = (until ?: return) - System.nanoTime()
        if (left <= 0) throw SocketTimeoutException("took too long")
        socket.soTimeout = TimeUnit.NANOSECONDS.toMillis(left).toInt().coerceAtLeast(1)
    }
}
