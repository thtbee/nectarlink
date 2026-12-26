// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.os.SystemClock
import android.util.Log
import app.nectarlink.core.NectarlinkException
import kotlinx.coroutines.CancellationException

/**
 * Input for a PC that this phone didn't send, and why (#1631), in the
 * activity log a problem report carries: the touchpad, keys and remote on
 * Control PC, and taps on the PC's screen. Input comes many times a second,
 * so each reason for each PC makes at most one line every
 * [InputDropLimiter.EVERY_MS], with how many were dropped since its last.
 *
 * Kinds and reasons are fixed words, never text from the PC or the user.
 */
internal object InputDrops {
    private const val TAG = "InputDrops"

    /** Control PC's touchpad, keys and remote (`remote.input`). */
    const val CONTROL = "control"

    /** Taps, keys and the pen on the PC's screen shown here (`mirror.input`). */
    const val SCREEN = "screen"

    private val limiter = InputDropLimiter()

    fun note(pcId: String, kind: String, reason: String) {
        val count = limiter.note(pcId, kind, reason, SystemClock.elapsedRealtime()) ?: return
        // The core writes it to the activity log, and to logcat with it.
        runCatching { app.nectarlink.core.logInputNotSent(pcId, kind, reason, count.toULong()) }
            .onFailure { Log.i(TAG, "input not sent kind=$kind reason=$reason count=$count") }
    }

    /** [note]s input the node refused or couldn't send, by [failureReason]. */
    fun failed(pcId: String, kind: String, error: Throwable) {
        if (error is CancellationException) return
        note(pcId, kind, failureReason(error))
    }

    /** Why the node didn't send input, as a word for the log. */
    fun failureReason(error: Throwable): String = when (error) {
        is NectarlinkException.Denied -> "denied"
        is NectarlinkException.Unsupported -> "unsupported"
        is NectarlinkException.Offline -> "pc_offline"
        is NectarlinkException.NotPaired -> "not_paired"
        is NectarlinkException.Timeout -> "timeout"
        is NectarlinkException.Network -> "network"
        is NectarlinkException -> "error"
        else -> "app_error"
    }

    /**
     * Why the PC's screen shown here takes no input now, or null when it
     * does: the same checks as the view's `canSendInput`, first one first.
     */
    fun screenBlockedReason(
        controlsEnabled: Boolean,
        viewing: Boolean,
        pcOnline: Boolean,
        captureFailed: Boolean,
        hasRenderedFrame: Boolean,
        awaitingFrame: Boolean,
        secureScreen: Boolean,
    ): String? = when {
        !controlsEnabled -> "view_only"
        !viewing -> "not_viewing"
        !pcOnline -> "pc_offline"
        captureFailed -> "capture_failed"
        !hasRenderedFrame -> "no_frame"
        awaitingFrame -> "switching_screen"
        secureScreen -> "secure_screen"
        else -> null
    }
}

/**
 * Counts dropped input by PC, kind and reason, and says when a line is due:
 * the first at once, then at most one every [everyMs] with the count since.
 */
internal class InputDropLimiter(private val everyMs: Long = EVERY_MS) {
    private class Seen(var loggedAt: Long, var count: Long)

    private val seen = HashMap<Triple<String, String, String>, Seen>()

    /** Notes one at [nowMs]; the number to log when a line is due, else null. */
    @Synchronized
    fun note(pcId: String, kind: String, reason: String, nowMs: Long): Long? {
        if (seen.size >= KEPT) seen.values.removeAll { nowMs - it.loggedAt >= everyMs }
        val key = Triple(pcId, kind, reason)
        val entry = seen[key] ?: run {
            seen[key] = Seen(nowMs, 0)
            return 1
        }
        entry.count++
        if (nowMs - entry.loggedAt < everyMs) return null
        val count = entry.count
        entry.loggedAt = nowMs
        entry.count = 0
        return count
    }

    companion object {
        const val EVERY_MS = 10_000L
        private const val KEPT = 64
    }
}
