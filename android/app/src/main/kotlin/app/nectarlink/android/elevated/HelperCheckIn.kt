// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import app.nectarlink.android.usb.AdbProbe
import java.security.MessageDigest
import java.util.concurrent.TimeUnit
import java.util.concurrent.locks.ReentrantLock
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec
import kotlin.concurrent.withLock

/**
 * How the app knows the helper it started runs as the shell (or root) before
 * it connects to it. Once the helper listens, it asks the app's adb probe
 * provider (`AdbProbeProvider`) for `helper/<port>/<proof>` with the shell's
 * `content` command. Android tells the provider the caller's kernel UID, which
 * no app can choose; the proof, an HMAC of the port keyed by the token the
 * helper was started with, ties that port to this start. The app connects to
 * the port, and sends the token, only after that.
 *
 * The token reaches the helper through whatever answered as adb, so on its own
 * it only shows the other end saw the start command. The UID comes from
 * Android, not from anything said over a socket. A helper from before this
 * check never checks in, so the app doesn't use it.
 */
internal object HelperCheckIn {
    /** The first path segment of a check-in, which the provider tells from a PC's probe by. */
    const val PATH = "helper"
    const val COLUMN = "helper"
    const val ACCEPTED = "ok"
    private const val CONTEXT = "nectarlink-helper-check-in\n"
    private val PROOF = Regex("[0-9a-f]{64}")
    private val USER = Regex("UserInfo\\{(\\d+):")

    /** The proof for [port] from a helper started with [token]. */
    fun proof(token: String, port: Int): String {
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(token.toByteArray(Charsets.UTF_8), "HmacSHA256"))
        return mac.doFinal((CONTEXT + port).toByteArray(Charsets.UTF_8)).joinToString("") { "%02x".format(it) }
    }

    /** The command the helper runs to check in for [port] with the app [packageName] in Android user [user]. */
    fun command(packageName: String, port: Int, proof: String, user: Int): List<String> =
        listOf("content", "query", "--user", user.toString(), "--uri", "content://$packageName.adbprobe/$PATH/$port/$proof")

    /** Whether the `content query` [output] says the app took the check-in (`Row: 0 helper=ok`). */
    fun accepted(output: String): Boolean =
        output.lineSequence().any { it.startsWith("Row:") && it.substringAfter(' ').contains("$COLUMN=$ACCEPTED") }

    /** The Android users in `pm list users`' [output], in its order. */
    fun users(output: String): List<Int> =
        USER.findAll(output).mapNotNull { it.groupValues[1].toIntOrNull() }.distinct().toList()

    /**
     * The port a check-in is for: from [callingUid], with the URI's path
     * [segments] (`helper`, the port, the proof). Null unless the caller is the
     * shell or root and the proof is right for [token].
     */
    fun portFor(callingUid: Int, segments: List<String>, token: String?): Int? {
        if (token == null || !AdbProbe.isShellOrRoot(callingUid)) return null
        if (segments.size != 3 || segments[0] != PATH) return null
        val port = segments[1].toIntOrNull()?.takeIf { it in 1..65535 && it.toString() == segments[1] } ?: return null
        val given = segments[2]
        if (!PROOF.matches(given)) return null
        return port.takeIf { MessageDigest.isEqual(proof(token, port).toByteArray(), given.toByteArray()) }
    }

    // ---- The app's side ----

    private val lock = ReentrantLock()
    private val changed = lock.newCondition()
    private var expected: String? = null
    private var checkedPort: Int? = null

    /** Waits for the helper started with [token] from now on, and forgets any earlier one. */
    fun expect(token: String) {
        lock.withLock {
            expected = token
            checkedPort = null
            changed.signalAll()
        }
    }

    /** Takes a check-in that reached the provider. True when it's from the helper being waited for. */
    fun report(callingUid: Int, segments: List<String>): Boolean = lock.withLock {
        val port = portFor(callingUid, segments, expected) ?: return false
        checkedPort = port
        changed.signalAll()
        true
    }

    /** Whether the helper started with [token] checked in for [port], waiting up to [timeoutMs] for it. */
    fun await(token: String, port: Int, timeoutMs: Long): Boolean = lock.withLock {
        var left = TimeUnit.MILLISECONDS.toNanos(timeoutMs)
        while (expected == token && checkedPort != port && left > 0) {
            left = changed.awaitNanos(left)
        }
        expected == token && checkedPort == port
    }
}
