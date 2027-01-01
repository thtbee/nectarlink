// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import java.io.IOException
import java.io.InputStream
import java.io.Reader
import java.net.ConnectException
import java.net.InetAddress
import java.net.Socket
import java.net.SocketTimeoutException
import java.security.MessageDigest
import java.security.SecureRandom
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

/**
 * How the app and the helper it started know each other, before a command
 * goes either way. Both know the token the helper was started with; it's never
 * sent. Each shows it does with an HMAC keyed by it:
 *
 *   app:    HELLO <app's nonce>
 *   helper: HELPER <helper's nonce> <HMAC>
 *   app:    APP <HMAC> <first line>
 *
 * Each HMAC covers who made it, both nonces and both ends of this one
 * connection (address and port of each, as that side sees them), and the app's
 * also its first line. So an answer is good for the connection it was made on
 * and no other: something else on the port, or in between, gets nothing it can
 * use, and the app says nothing to it.
 *
 * App and helper come from the same APK. A helper left by an earlier install
 * doesn't know these lines and closes the connection; the app forgets it, and
 * it ends by itself once its APK is gone ([InputServer]).
 */
internal object HelperProof {
    const val HELLO = "HELLO "
    const val HELPER = "HELPER "
    const val APP = "APP "
    private const val NONCE_BYTES = 32
    private const val MAC_CHARS = 64
    /** A line of signing in, the first request with it: an app window's is the longest, a few hundred. */
    internal const val MAX_SIGN_IN_CHARS = 1024
    private const val CONTEXT = "nectarlink-helper-2"
    private const val REACH_PAUSE_MS = 500L

    fun nonce(): String = ByteArray(NONCE_BYTES).also(SecureRandom()::nextBytes).toHex()

    /** The two ends of a connection, the same text on both sides of it. */
    internal fun ends(listener: InetAddress, listenerPort: Int, client: InetAddress, clientPort: Int): String =
        "${listener.address.toHex()} $listenerPort ${client.address.toHex()} $clientPort"

    /** What the side [who] ([HELPER] or [APP]) answers on the connection [ends], with [request] the app's first line. */
    internal fun answer(token: String, who: String, ends: String, appNonce: String, helperNonce: String, request: String = ""): String {
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(token.toByteArray(Charsets.UTF_8), "HmacSHA256"))
        // The request is last and has no line break in it: no two sets of parts read the same.
        val said = listOf(CONTEXT, who.trim(), ends, appNonce, helperNonce, request).joinToString("\n")
        return mac.doFinal(said.toByteArray(Charsets.UTF_8)).toHex()
    }

    /** Compared in constant time. */
    private fun same(expected: String, given: String): Boolean =
        MessageDigest.isEqual(expected.toByteArray(Charsets.UTF_8), given.toByteArray(Charsets.UTF_8))

    private fun isHex(text: String, chars: Int): Boolean =
        text.length == chars && text.all { it in '0'..'9' || it in 'a'..'f' }

    /**
     * The helper's side of [client], read through [reader]: the app's first
     * line once it showed it's the app, or null when it's anything else.
     */
    fun admit(client: Socket, token: String, reader: Reader): String? {
        val hello = with(InputServer) { reader.nextLine(MAX_SIGN_IN_CHARS) } ?: return null
        if (!hello.startsWith(HELLO)) return null
        val appNonce = hello.removePrefix(HELLO).takeIf { isHex(it, NONCE_BYTES * 2) } ?: return null
        val ends = ends(client.localAddress, client.localPort, client.inetAddress, client.port)
        val helperNonce = nonce()
        client.getOutputStream().apply {
            write("$HELPER$helperNonce ${answer(token, HELPER, ends, appNonce, helperNonce)}\n".toByteArray(Charsets.UTF_8))
            flush()
        }
        val app = with(InputServer) { reader.nextLine(MAX_SIGN_IN_CHARS) } ?: return null
        if (!app.startsWith(APP)) return null
        val given = app.removePrefix(APP).substringBefore(' ')
        val request = app.removePrefix(APP).substringAfter(' ', "")
        if (request.isEmpty() || !same(answer(token, APP, ends, appNonce, helperNonce, request), given)) return null
        return request
    }

    /**
     * The app's side: connects to the helper on [port], checks it holds
     * [token] on this very connection, then sends [request] the same way.
     * Throws when it doesn't answer in [timeoutMs] or answers wrong; it was
     * told nothing then.
     *
     * Each of [addresses] is tried in turn, since the helper may have got only
     * `127.0.0.1` ([Loopback], #1250). The first that takes the connection is
     * the one: a helper that is busy isn't looked for on the other address.
     */
    fun open(port: Int, token: String, request: String, timeoutMs: Int, addresses: List<InetAddress> = Loopback.candidates()): Socket {
        require('\n' !in request && '\r' !in request) { "one line" }
        val socket = Loopback.connect(port, timeoutMs, addresses)
        try {
            socket.tcpNoDelay = true
            val input = TimedInput(socket, timeoutMs.toLong())
            val out = socket.getOutputStream()
            val appNonce = nonce()
            out.write("$HELLO$appNonce\n".toByteArray(Charsets.UTF_8))
            out.flush()
            val ends = ends(socket.inetAddress, socket.port, socket.localAddress, socket.localPort)
            val reply = readLine(input)
            val helperNonce = reply.removePrefix(HELPER).substringBefore(' ')
            val given = reply.substringAfterLast(' ', "")
            if (!reply.startsWith(HELPER) || !isHex(helperNonce, NONCE_BYTES * 2) || !isHex(given, MAC_CHARS) ||
                !same(answer(token, HELPER, ends, appNonce, helperNonce), given)
            ) {
                throw IOException("the helper on port $port didn't show it's ours")
            }
            input.noLimit()
            out.write("$APP${answer(token, APP, ends, appNonce, helperNonce, request)} $request\n".toByteArray(Charsets.UTF_8))
            out.flush()
            return socket
        } catch (e: Exception) {
            runCatching { socket.close() }
            throw e
        }
    }

    /**
     * [open] for a helper that was already running, which may be the only one to be had: with no
     * Wi-Fi, Wireless debugging can't start another (#1791). One that's there but didn't sign the
     * app in, because it was busy, is asked once more. Where nothing listens it's gone.
     */
    fun <T> reach(pauseMs: Long = REACH_PAUSE_MS, open: () -> T): T = try {
        open()
    } catch (e: IOException) {
        if (nothingListens(e)) throw e
        Thread.sleep(pauseMs)
        open()
    }

    /** Whether every loopback address refused the connection ([Loopback.connect]). */
    private fun nothingListens(e: IOException): Boolean =
        e is ConnectException && e.suppressed.none { it is SocketTimeoutException }

    /** One line, read byte by byte so nothing after it is taken from the stream. */
    private fun readLine(input: InputStream): String {
        val line = StringBuilder()
        while (true) {
            val b = input.read()
            if (b < 0 || b == '\n'.code) return line.toString()
            if (line.length >= MAX_SIGN_IN_CHARS) throw IOException("answer too long")
            line.append(b.toChar())
        }
    }

    private fun ByteArray.toHex(): String = joinToString("") { "%02x".format(it) }
}
