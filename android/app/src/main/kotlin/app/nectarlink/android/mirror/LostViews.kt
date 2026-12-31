// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.content.Context
import android.os.SystemClock
import app.nectarlink.android.banking.BankingPause

/**
 * What each PC saw of this phone until its connection was lost (#1877). A PC that comes back
 * soon may ask for that again by itself (`no_prompt`), and gets it without a question here, or
 * a no: nobody asked for it just now, so nobody is asked.
 *
 * A PC that closed its own window looks the same from here, which is no harm: only that PC
 * gets it, and it doesn't ask. What was stopped on this phone never comes back this way
 * ([ShareStops]). Only in memory: after a restart the PC's user clicks.
 */
internal object LostViews {
    /** Longer than a PC waits, as the two don't notice a lost connection at the same moment. */
    const val KEEP_MS = 60_000L

    /** The screen ([app] is null), or an app in the PC's window [session]. */
    data class View(val session: UInt, val app: String? = null, val userId: Int = 0) {
        val sight get() = if (app == null) ScreenYes.Sight.SCREEN else ScreenYes.Sight.APP_WINDOWS
    }

    val SCREEN = View(0u)

    private class Lost(val atMs: Long, val stops: Int)

    private val lost = HashMap<Pair<String, View>, Lost>()

    /** [pcId] doesn't see [view] any more. [stops] are those until it began. */
    @Synchronized
    fun add(pcId: String, view: View, stops: Int, now: Long = SystemClock.elapsedRealtime()) {
        lost.values.removeAll { now - it.atMs >= KEEP_MS }
        lost[pcId to view] = Lost(now, stops)
    }

    /** Whether [pcId] saw [view] until a moment ago, and nobody here has stopped it since it began. */
    @Synchronized
    fun holds(pcId: String, view: View, now: Long = SystemClock.elapsedRealtime()): Boolean {
        val then = lost[pcId to view] ?: return false
        return now - then.atMs < KEEP_MS && ShareStops.count(pcId, view.sight) == then.stops
    }

    /**
     * Whether [view] goes on for [pcId] without a question. [open]: this phone hasn't noticed
     * yet that the connection was lost, and still has it open.
     */
    fun comesBack(context: Context, pcId: String, view: View, open: Boolean): Boolean =
        (open || holds(pcId, view)) && !MirrorAsk.mustAsk(context, pcId) && !BankingPause.isPaused(context)
}
