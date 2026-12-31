// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.os.SystemClock

/**
 * After a no, a PC's next requests get that same no by themselves for a moment, longer with
 * each no. The first is short, for a Not now that was tapped by mistake. For [QUIET_MS] the
 * question also doesn't open on the screen by itself: it waits in its notification. A yes
 * ends both. Only in memory.
 */
internal object AskPause {
    /** How long after the first no, the second, and so on; the last for all after it. */
    internal val PAUSES_MS = longArrayOf(5_000L, 20_000L, 60_000L, 5 * 60_000L)

    /** After this long without a no, the next one counts as the first again. */
    internal const val QUIET_MS = 10 * 60_000L

    private class Noes(val count: Int, val lastAt: Long)

    private val noes = HashMap<String, Noes>()

    @Synchronized
    fun no(pcId: String, now: Long = SystemClock.elapsedRealtime()) {
        noes[pcId] = Noes(count = (recent(pcId, now)?.count ?: 0) + 1, lastAt = now)
    }

    @Synchronized
    fun lift(pcId: String) {
        noes -= pcId
    }

    /** Whether a request of [pcId] gets a no without asking anyone. */
    @Synchronized
    fun holds(pcId: String, now: Long = SystemClock.elapsedRealtime()): Boolean {
        val said = recent(pcId, now) ?: return false
        return now - said.lastAt < PAUSES_MS[(said.count - 1).coerceAtMost(PAUSES_MS.lastIndex)]
    }

    /** Whether a question of [pcId] stays off the screen until it's tapped. */
    @Synchronized
    fun quiet(pcId: String, now: Long = SystemClock.elapsedRealtime()): Boolean = recent(pcId, now) != null

    /** Whether a no came after [askedAt], when [pcId] asked: it was for that question too. */
    @Synchronized
    fun answered(pcId: String, askedAt: Long, now: Long = SystemClock.elapsedRealtime()): Boolean =
        recent(pcId, now)?.let { askedAt < it.lastAt } == true

    private fun recent(pcId: String, now: Long): Noes? = noes[pcId]?.takeIf { now - it.lastAt in 0 until QUIET_MS }
}
