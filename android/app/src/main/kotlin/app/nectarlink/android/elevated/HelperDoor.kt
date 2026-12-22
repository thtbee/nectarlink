// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import java.io.BufferedReader
import java.net.ServerSocket
import java.net.Socket
import java.security.MessageDigest
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.SynchronousQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit

/**
 * The helper's listener: takes connections on [server], lets each one sign in
 * with the token and hands the ones that did to [serve] with their first line.
 */
internal class HelperDoor(
    private val server: ServerSocket,
    private val token: String,
    private val log: (String) -> Unit = { System.err.println(it) },
    private val serve: (client: Socket, reader: BufferedReader, first: String) -> Unit,
) {
    private val pool = ThreadPoolExecutor(0, MAX_CLIENTS, 60L, TimeUnit.SECONDS, SynchronousQueue()) { r ->
        Thread(r, "nectarlink-input-client")
    }

    /** Takes connections until [server] is closed. */
    fun run() {
        while (!server.isClosed) {
            val client = runCatching { server.accept() }.getOrNull() ?: continue
            try {
                pool.execute {
                    // One connection failing (an Android audio bug, #518) must
                    // not take the helper, and so input and mirroring, with it.
                    runCatching { client.use(::signIn) }.onFailure { log("connection failed: $it") }
                }
            } catch (_: RejectedExecutionException) {
                runCatching { client.close() }
            }
        }
    }

    private fun signIn(client: Socket) = with(InputServer) {
        client.tcpNoDelay = true
        client.soTimeout = SIGN_IN_READ_MS
        val reader = client.getInputStream().bufferedReader()
        var given = runCatching { reader.nextLine(MAX_TOKEN_CHARS) }.getOrNull() ?: return
        // The app first checks this is the helper it started (HelperProof).
        if (runCatching { HelperProof.answerIfChallenge(given, token, client.getOutputStream()) }.getOrElse { return }) {
            given = runCatching { reader.nextLine(MAX_TOKEN_CHARS) }.getOrNull() ?: return
        }
        // Compared in constant time: the token is the only key.
        if (!MessageDigest.isEqual(given.toByteArray(), token.toByteArray())) return
        val first = runCatching { reader.nextLine(MAX_LINE_CHARS) }.getOrNull() ?: return
        client.soTimeout = 0
        serve(client, reader, first)
    }

    private companion object {
        const val SIGN_IN_READ_MS = 2_000
        const val MAX_CLIENTS = 16
    }
}
