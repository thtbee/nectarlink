// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.os.SystemClock

/**
 * One Allow for a PC that has to ask ([MirrorAsk]) covers the screen and its app windows
 * alike: an app window reaches any app, so the two aren't asked apart. It lasts while the PC
 * sees either and [AFTER_MS] longer, so changing from one to the other, a new quality or a
 * short drop of the link doesn't ask again. Only what the PC saw under it makes it last:
 * never the phone's sound, and a yes that's over stays over. Stop on the phone ends it at
 * once. Only in memory: after a restart the PC asks.
 */
internal object ScreenYes {
    const val AFTER_MS = 60_000L

    /** What a PC sees of the phone. */
    enum class Sight { SCREEN, APP_WINDOWS }

    private class Yes(var until: Long) {
        val seen = mutableSetOf<Sight>()

        fun holds(now: Long) = seen.isNotEmpty() || now < until
    }

    private val given = HashMap<String, Yes>()

    @Synchronized
    fun give(pcId: String, now: Long = SystemClock.elapsedRealtime()) {
        val until = now + AFTER_MS
        valid(pcId, now)?.let { it.until = until } ?: run { given[pcId] = Yes(until) }
    }

    /** [pcId] got its first picture of [sight]. */
    @Synchronized
    fun sees(pcId: String, sight: Sight, now: Long = SystemClock.elapsedRealtime()) {
        valid(pcId, now)?.seen?.add(sight)
    }

    /** [pcId] doesn't see [sight] any more, and that wasn't ended on this phone. */
    @Synchronized
    fun ended(pcId: String, sight: Sight, now: Long = SystemClock.elapsedRealtime()) {
        val yes = valid(pcId, now) ?: return
        if (yes.seen.remove(sight)) yes.until = now + AFTER_MS
    }

    @Synchronized
    fun takeBack(pcId: String) {
        given -= pcId
    }

    @Synchronized
    fun covers(pcId: String, now: Long = SystemClock.elapsedRealtime()): Boolean = valid(pcId, now) != null

    /** The yes of [pcId]; one that's over goes. */
    private fun valid(pcId: String, now: Long): Yes? {
        val yes = given[pcId] ?: return null
        if (!yes.holds(now)) given -= pcId
        return yes.takeIf { it.holds(now) }
    }
}
