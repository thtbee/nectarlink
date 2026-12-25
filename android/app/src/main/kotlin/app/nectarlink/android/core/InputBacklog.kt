// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.os.SystemClock

/**
 * Which waiting input for a PC is too late to send. Input goes out one at a
 * time, each once the PC answered the one before, so while a PC hangs a held
 * Delete piles up here, and all of it would run the moment the PC is back.
 * What waited behind a send that took [stuckMs] or longer isn't sent any more.
 *
 * A long queue the PC answers steadily (voice typing taking a sentence back,
 * over a slow link) is never late, however long its end waits.
 */
internal class InputBacklog(
    private val stuckMs: Long = STUCK_MS,
    private val now: () -> Long = SystemClock::elapsedRealtime,
) {
    /** When the send under way began, or its last answer came. */
    private var waitingSince = 0L

    /** What was queued before this is late. */
    private var lateBefore = Long.MIN_VALUE

    /** The time to keep with input as it's queued, for [isLate]. */
    fun stamp(): Long = now()

    /** A send starts. */
    @Synchronized
    fun sending() {
        waitingSince = now()
    }

    /** The PC answered, or the send failed; called for each part of a send that has several. */
    @Synchronized
    fun answered() {
        val at = now()
        if (at - waitingSince >= stuckMs) lateBefore = at
        waitingSince = at
    }

    /** Whether input queued at [stamp] waited behind a send that got stuck. */
    @Synchronized
    fun isLate(stamp: Long): Boolean = stamp < lateBefore

    companion object {
        /** Longer than a hiccup of the Wi-Fi, short enough that nobody still means the key. */
        const val STUCK_MS = 1_500L
    }
}
